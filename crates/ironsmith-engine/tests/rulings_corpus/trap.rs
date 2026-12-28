//! Price quotes use the named spell's real cost computation at announcement.
//! Traps here begin after the condition check. Other cases use legal actions.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AttackTarget, AttackerInfo, CastingMethod, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, ManaCost, ManaSymbol, StackEntry, Step, Subtype, UnifiedObjectSnapshot,
    compute_legal_actions,
    decision::{SelectFirstDecisionMaker as First, spell_mana_cost_for_cast},
    decisions::context::NumberContext,
    game_loop::resolve_stack_entry_with,
};
fn body(g: &mut GameState, p: PlayerId, z: Zone, kind: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Control")
        .card_types(vec![CardType::Creature])
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue]).add_generic(4))
        .subtypes(vec![kind])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn offer(g: &GameState, id: ObjectId, alt: bool) -> Option<LegalAction> {
    compute_legal_actions(g, A).unwrap().into_iter().find(|a| {
        matches!(a,LegalAction::CastSpell{spell_id,casting_method,..}
        if *spell_id==id&&matches!(casting_method,CastingMethod::Normal)!=alt)
    })
}
struct Small;
impl DecisionMaker for Small {
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(ironsmith::Target, u32)> {
        assert_eq!(c.total, 2);
        assert!((1..=2).contains(&c.targets.len()));
        c.targets
            .iter()
            .map(|t| (t.target.clone(), 2 / c.targets.len() as u32))
            .collect()
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        2.min(c.max).max(c.min)
    }
}
fn cast(g: &mut GameState, id: ObjectId, alt: bool) -> ObjectId {
    let key = g.object(id).unwrap().stable_id;
    let a = offer(g, id, alt).expect("expected legal cast");
    act(g, A, a, &mut Small).unwrap();
    let spell = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    spell
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn quote(c: &Case, want: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A));
    let original = c.def.card.mana_cost.as_ref().unwrap();
    let spell = g.object(id).unwrap();
    let normal =
        spell_mana_cost_for_cast(&g, A, spell, &CastingMethod::Normal, Zone::Hand).unwrap();
    assert_eq!(normal.to_oracle(), original.to_oracle());
    let alt = c
        .def
        .alternative_casts
        .first()
        .expect("printed alternative");
    g.object_mut(id).unwrap().cast_alternative_method = Some(Box::new(alt.clone()));
    let spell = g.object(id).unwrap();
    let other =
        spell_mana_cost_for_cast(&g, A, spell, &CastingMethod::Alternative(0), Zone::Hand).unwrap();
    assert_eq!(other.to_oracle(), want);
    assert_eq!(
        spell.mana_cost.as_ref().unwrap().to_oracle(),
        original.to_oracle()
    );
    assert_eq!(
        UnifiedObjectSnapshot::from_object(spell, &g).mana_value(),
        original.mana_value()
    );
    assert_eq!(
        spell_mana_cost_for_cast(&g, A, spell, &CastingMethod::Normal, Zone::Hand)
            .unwrap()
            .to_oracle(),
        normal.to_oracle()
    );
}
fn pitch(c: &Case) {
    let mut g = game();
    if c.name == "Commandeer" {
        let d = CardDefinitionBuilder::new(CardId::new(), "Target")
            .card_types(vec![CardType::Sorcery])
            .build();
        let s = g.create_object_from_definition(&d, B, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, B));
    }
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let first = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let wrong = CardDefinitionBuilder::new(CardId::new(), "Colorless")
        .card_types(vec![CardType::Artifact])
        .build();
    let keep = g.create_object_from_definition(&wrong, A, Zone::Hand);
    assert!(
        offer(&g, id, true).is_none(),
        "cannot exile spell to pay for itself"
    );
    let second = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let keys = [first, second].map(|x| g.object(x).unwrap().stable_id);
    g.turn.active_player = B;
    assert_eq!(offer(&g, id, true).is_some(), c.def.card.is_instant());
    g.turn.active_player = A;
    assert!(offer(&g, id, false).is_none());
    cast(&mut g, id, true);
    for key in keys {
        assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
    }
    assert_eq!(g.object(keep).unwrap().zone, Zone::Hand);
}
fn runner(c: &Case) {
    for (assassin, commander) in [(false, false), (true, false), (false, true)] {
        let mut g = game();
        let attacker = body(
            &mut g,
            A,
            Zone::Battlefield,
            if assassin {
                Subtype::Assassin
            } else {
                Subtype::Wizard
            },
        );
        if commander {
            g.set_as_commander(attacker, A);
        }
        body(&mut g, A, Zone::Battlefield, Subtype::Wizard);
        body(&mut g, A, Zone::Graveyard, Subtype::Wizard);
        body(&mut g, B, Zone::Battlefield, Subtype::Wizard);
        let id = if c.name == "Ezio Auditore da Firenze" {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            body(&mut g, A, Zone::Hand, Subtype::Assassin)
        } else {
            g.create_object_from_definition(&c.def, A, Zone::Hand)
        };
        fund(&mut g, "3uubbrrwgg");
        assert!(offer(&g, id, true).is_none());
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: attacker,
            target: AttackTarget::Player(B),
        });
        combat.block_declaration_complete = true;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::CombatDamage);
        g.combat = Some(combat.clone());
        ironsmith::execute_combat_damage_step(&mut g, &combat, false);
        assert_eq!(g.player(B).unwrap().life, 18);
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        g.combat = None;
        assert_eq!(
            offer(&g, id, true).is_some(),
            assassin || commander,
            "after combat"
        );
        g.move_object_by_effect(attacker, Zone::Hand).unwrap();
        assert_eq!(
            offer(&g, id, true).is_some(),
            assassin || commander,
            "damage source gone"
        );
    }
}
fn beam(c: &Case, key: &str, cost: &str) {
    let mut g = game();
    let grant = c.name == "Scotty, Miracle Worker";
    let d = if grant {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        subject(&json!({"route":"divination","faces":["Divination"]})).remove(0)
    } else {
        c.def.clone()
    };
    let source = body(&mut g, B, Zone::Battlefield, Subtype::Wizard);
    for _ in 0..6 {
        body(&mut g, A, Zone::Library, Subtype::Wizard);
    }
    let card = g.create_object_from_definition(&d, A, Zone::Library);
    let stable = g.object(card).unwrap().stable_id;
    fund(&mut g, cost);
    let anchor = body(&mut g, A, Zone::Battlefield, Subtype::Wizard);
    let key_anchor = g.object(anchor).unwrap().stable_id;
    g.push_to_stack(StackEntry::ability(anchor, A, vec![Effect::mill(1)]));
    resolve(&mut g);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(id).unwrap().zone, Zone::Graveyard);
    let mut alone = g.clone();
    alone.move_object_by_effect(anchor, Zone::Exile).unwrap();
    assert!(offer(&alone, id, true).is_none(), "no returnable creature");
    if key == "timing" {
        let mut other = g.clone();
        other.turn.active_player = B;
        assert_eq!(
            offer(&other, id, true).is_some(),
            d.card.is_instant() && !grant
        );
    }
    let spell = cast(&mut g, id, true);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    let returned = g.find_object_by_stable_id(key_anchor).unwrap();
    assert_eq!(g.object(returned).unwrap().zone, Zone::Hand);
    if key == "leave" {
        for effect in [
            Effect::counter(ChooseSpec::SpecificObject(spell)),
            Effect::move_to_zone(ChooseSpec::SpecificObject(spell), Zone::Hand, false),
        ] {
            let mut fork = g.clone();
            fork.push_to_stack(StackEntry::ability(source, B, vec![effect]));
            resolve(&mut fork);
            assert_eq!(
                fork.object(fork.find_object_by_stable_id(stable).unwrap())
                    .unwrap()
                    .zone,
                Zone::Exile
            );
        }
        resolve(&mut g);
        assert_eq!(
            g.object(g.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            Zone::Exile
        );
    }
}
fn flash() {
    let mut g = game();
    let mut d =
        subject(&json!({"route":"alchemist-s-retrieval","faces":["Alchemist's Retrieval"]}))
            .remove(0);
    let flash = CardDefinitionBuilder::new(CardId::new(), "Flashback grant")
        .flashback(ManaCost::from_symbols(vec![ManaSymbol::Blue]))
        .build();
    d.alternative_casts.extend(flash.alternative_casts);
    let id = g.create_object_from_definition(&d, A, Zone::Graveyard);
    let other = body(&mut g, B, Zone::Battlefield, Subtype::Wizard);
    fund(&mut g, "3uuu");
    assert!(
        offer(&g, id, true).is_none(),
        "flashback cannot remove the controller restriction"
    );
    let own = body(&mut g, A, Zone::Battlefield, Subtype::Wizard);
    cast(&mut g, id, true);
    assert_eq!(
        g.stack.last().unwrap().targets,
        vec![ironsmith::Target::Object(own)]
    );
    resolve(&mut g);
    assert!(g.battlefield.contains(&other) && !g.battlefield.contains(&own));
}
fn remove(c: &Case, cost: &str) {
    let mut g = game();
    let name = c.name.as_str();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let victim = body(
        &mut g,
        if name == "Winged Portent" { A } else { B },
        Zone::Battlefield,
        Subtype::Wizard,
    );
    for _ in 0..5 {
        body(&mut g, A, Zone::Library, Subtype::Wizard);
    }
    if name == "Dread Fugue" {
        body(&mut g, A, Zone::Hand, Subtype::Wizard);
        body(&mut g, B, Zone::Hand, Subtype::Wizard);
    }
    if name == "Wash Away" {
        let target = body(&mut g, A, Zone::Hand, Subtype::Wizard);
        fund(&mut g, "4u");
        cast(&mut g, target, false);
    }
    let pips = cost
        .to_lowercase()
        .replace(['{', '}'], "")
        .replace('x', "2");
    fund(&mut g, &pips);
    let cast_id = cast(&mut g, id, true);
    assert_eq!(
        g.object(cast_id)
            .unwrap()
            .mana_cost
            .as_ref()
            .unwrap()
            .to_oracle(),
        c.def.card.mana_cost.as_ref().unwrap().to_oracle()
    );
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    resolve(&mut g);
    if name == "Parasitic Grasp" {
        // The non-Human Wizard takes lethal damage. It dies at the next
        // state-based action check, after the cleaved spell finishes.
        assert_eq!(g.damage_on(victim), 3);
        assert_eq!(g.player(A).unwrap().life, 23);
        ironsmith::apply_state_based_actions(&mut g).unwrap();
    }
    match name {
        "Alchemist's Gambit" => {
            assert_eq!(g.turn_store.extra_turns.len(), 1);
            assert!(
                g.effect_store.delayed_triggers.is_empty(),
                "cleave removes loss trigger"
            );
        }
        "Alchemist's Retrieval" | "Lunar Rejection" => {
            assert!(!g.battlefield.contains(&victim));
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
        }
        "Fierce Retribution" | "Parasitic Grasp" | "Path of Peril" => {
            assert!(!g.battlefield.contains(&victim));
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        }
        "Lantern Flare" => assert_eq!(g.player(A).unwrap().life, 22),
        "Dig Up" | "Winged Portent" => assert_eq!(g.player(A).unwrap().hand.len(), 1),
        "Dread Fugue" => assert_eq!(
            g.player(A).unwrap().hand.len() + g.player(B).unwrap().hand.len(),
            1
        ),
        "Inspired Idea" => {
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
            for _ in 0..4 {
                body(&mut g, A, Zone::Hand, Subtype::Wizard);
            }
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::Cleanup);
            assert!(ironsmith::turn::get_cleanup_discard_spec(&g).is_none());
        }
        "Wash Away" => assert!(g.stack.is_empty()),
        _ => panic!("unexpected cleave spell"),
    }
}
pub(super) fn run(c: &Case) {
    let parts = c.scenario.split(':').collect::<Vec<_>>();
    match parts[0] {
        "beam" => beam(c, parts[1], parts[2]),
        "pitch" => pitch(c),
        "runner" => runner(c),
        "cleave" | "ordinary" | "trap" => quote(c, parts[1]),
        "remove" => remove(c, parts[1]),
        "shared" if parts[1] == "flash" => flash(),
        _ => panic!("unexpected alternative payment"),
    }
}
