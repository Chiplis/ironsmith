//! Prices are quoted after choices, comparing the generic and colored parts separately.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost,
    ManaSymbol::{Black, Blue, Green, Red, White},
    ObjectFilter, StackEntry, Subtype, Target, TotalCost, compute_legal_actions,
    decision::{
        ActivationCostAbility, SelectFirstDecisionMaker as First,
        calculate_effective_activation_total_cost_for_ability as activation,
        calculate_effective_mana_cost_with_chosen_targets as quote,
    },
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    game_loop::resolve_stack_entry_with,
    object::AttachmentTarget,
};
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn check(g: &GameState, id: ObjectId, base: &ManaCost, targets: &[Target], delta: i32) {
    let expected = if delta > 0 {
        base.add_generic(delta as u32)
    } else {
        base.reduce_generic(delta.unsigned_abs())
    };
    let o = g.object(id).unwrap();
    let actual = quote(g, A, o, base, targets);
    assert_eq!(
        (actual.generic_mana_total(), actual.reduce_generic(100)),
        (expected.generic_mana_total(), expected.reduce_generic(100)),
        "adjustment {delta}"
    );
    assert_eq!(o.mana_cost_owned().unwrap(), *base);
}
fn floor(c: &Case) {
    let g = &mut game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let base = c.def.card.mana_cost.as_ref().unwrap();
    check(g, id, base, &[], 0);
    let (types, owner, zone) = match c.id {
        5838 | 14373 | 68938 => (vec![Instant], A, Zone::Graveyard),
        26577 | 47601 | 76146 => (vec![Creature], A, Zone::Graveyard),
        11242 => (vec![Artifact, Creature], A, Zone::Graveyard),
        50137 | 6672 => (vec![Creature], B, Zone::Battlefield),
        26096 => (vec![Artifact], A, Zone::Battlefield),
        _ => (vec![Creature], A, Zone::Battlefield),
    };
    for n in 1..=base.generic_mana_total() + 2 {
        let pt = if matches!(c.id, 26377 | 26383) {
            n as i32
        } else {
            1
        };
        let d = CardDefinitionBuilder::new(CardId::new(), "Contributor")
            .card_types(types.clone())
            .power_toughness(PowerToughness::fixed(pt, pt))
            .build();
        let x = g.create_object_from_definition(&d, owner, zone);
        if c.id == 29764 {
            g.add_counters(x, CounterType::PlusOnePlusOne, 2).unwrap();
        }
        g.refresh_continuous_state().unwrap();
        check(g, id, base, &[], -(n as i32));
    }
}
fn modifier(c: &Case) {
    for d in &c.faces {
        if c.id == 27056 && d.card.card_types.contains(&Sorcery) {
            continue;
        }
        let g = &mut game();
        let x = creature(g, "Bearer", 3, 2);
        let targets = if c.id == 36759 {
            vec![Target::Object(x)]
        } else {
            vec![]
        };
        let t = if c.id == 21572 { Artifact } else { Instant };
        if c.id == 16215 {
            g.turn.active_player = B;
        }
        let src = put(g, d);
        if c.id == 27056 {
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
        }
        g.refresh_continuous_state().unwrap();
        for n in [0, 1, 5] {
            let base = ManaCost::from_symbols(vec![Blue, Green]).add_generic(n);
            let test = CardDefinitionBuilder::new(CardId::new(), "Sample")
                .card_types(vec![t])
                .mana_cost(base.clone())
                .build();
            let id = g.create_object_from_definition(&test, A, Zone::Hand);
            let delta = match c.id {
                16215 => 3,
                27056 => -3,
                36759 => -2,
                _ => -1,
            };
            check(g, id, &base, &targets, delta);
            if c.id == 36759 {
                check(g, id, &base, &[], 0);
            }
            if c.id == 16215 {
                let med = super::subject(
                    &serde_json::json!({"route":"sapphire-medallion","faces":["Sapphire Medallion"]}),
                );
                put(g, &med[0]);
                g.refresh_continuous_state().unwrap();
                check(g, id, &base, &[], 2);
                break;
            }
        }
    }
}
fn equipment(c: &Case) {
    let g = &mut game();
    let src = put(g, &c.def);
    let y = creature(g, "Other", 2, 2);
    let x = if matches!(c.id, 63390 | 63391) {
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(y)));
        y
    } else if matches!(c.id, 11965 | 11966 | 23412 | 30469 | 30470) {
        src
    } else {
        y
    };
    let n = match c.id {
        11965 | 11966 | 30469 | 30470 => 2,
        23412 | 63390 | 63391 => 3,
        _ => 1,
    };
    g.refresh_continuous_state().unwrap();
    if c.id == 63391 {
        let base = ManaCost::from_symbols(vec![Green]).add_generic(1);
        let aura = CardDefinitionBuilder::new(CardId::new(), "Aura")
            .card_types(vec![Enchantment])
            .subtypes(vec![Subtype::Aura])
            .mana_cost(base.clone())
            .build();
        let id = g.create_object_from_definition(&aura, A, Zone::Hand);
        check(g, id, &base, &[Target::Object(x)], -3);
    }
    // Price a real reconfigure, a restricted equip and an ordinary equip, including alternate mana quotes.
    for (route, name, equip) in [
        ("wrecking-ball-arm", "Wrecking Ball Arm", true),
        ("lion-sash", "Lion Sash", false),
    ] {
        let d = &super::subject(&serde_json::json!({"route":route,"faces":[name]}))[0];
        let obj = put(g, d);
        let mut tested = 0;
        for (i, a) in d.abilities.iter().enumerate() {
            let AbilityKind::Activated(a) = &a.kind else {
                continue;
            };
            if !equip
                && a.mana_cost
                    .mana_cost()
                    .map(|m| m.generic_mana_total())
                    .unwrap_or(0)
                    == 0
            {
                continue;
            }
            let facts = ActivationCostAbility::at(g, A, obj, i).unwrap();
            assert_eq!(facts.equip, equip);
            tested += 1;
            for base in [
                a.mana_cost.mana_cost().unwrap().clone(),
                ManaCost::from_symbols(vec![Green]).add_generic(1),
                ManaCost::from_symbols(vec![Green]),
                ManaCost::from_generic(1),
                ManaCost::from_generic(2),
                ManaCost::from_generic(3),
            ] {
                let actual = activation(
                    g,
                    A,
                    obj,
                    &TotalCost::mana(base.clone()),
                    &[Target::Object(x)],
                    Some(&facts),
                )
                .mana_cost()
                .cloned()
                .unwrap_or_else(|| ManaCost::from_generic(0));
                let expected = base.reduce_generic(if equip { n } else { 0 });
                assert_eq!(
                    (actual.generic_mana_total(), actual.reduce_generic(100)),
                    (expected.generic_mana_total(), expected.reduce_generic(100)),
                    "{name} {base:?}"
                );
            }
        }
        assert!(tested >= if equip { 2 } else { 1 });
    }
}
fn cast(g: &mut GameState, id: ObjectId, dm: &mut impl DecisionMaker) {
    let a = compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
        .expect("cast unavailable");
    act(g, A, a, dm).unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
// Historical only. The modern Egg reminder says "Activate only as an instant".
// Contrast the current payment window with an ordinary activation before casting.
fn egg(c: &Case) {
    let g = &mut game();
    let egg = put(g, &c.def);
    let colors = match c.id {
        15462 => vec![Blue, Black],
        43714 => vec![Red, Green],
        58020 => vec![Black, Red],
        59823 => vec![White, Blue],
        64116 => vec![Green, White],
        _ => unreachable!(),
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Requires both colors")
        .card_types(vec![Instant])
        .mana_cost(ManaCost::from_symbols(colors))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build();
    let spell = g.create_object_from_definition(&d, A, Zone::Hand);
    g.create_object_from_definition(&d, A, Zone::Library);
    fund(g, "2");
    let mut ordinary = g.clone();
    // These draw abilities use the stack. Sacrifice and mana payment
    // are costs, while both the mana and the card arrive on resolution.
    let actions = compute_legal_actions(&ordinary, A).unwrap();
    assert!(!actions.iter().any(|action| matches!(
        action, LegalAction::ActivateManaAbility { source, .. } if *source == egg
    )));
    let action = actions
        .into_iter()
        .find(|action| matches!(action, LegalAction::ActivateAbility { source, .. } if *source == egg))
        .expect("Egg must offer an ordinary activated ability");
    act(&mut ordinary, A, action, &mut First).unwrap();
    assert_eq!(ordinary.stack.len(), 1);
    assert!(!ordinary.battlefield.contains(&egg));
    assert_eq!(ordinary.player(A).unwrap().mana_pool.total(), 0);
    assert_eq!(ordinary.player(A).unwrap().hand.len(), 1);
    resolve(&mut ordinary);
    assert!(ordinary.stack.is_empty());
    assert_eq!(ordinary.player(A).unwrap().mana_pool.total(), 2);
    assert_eq!(ordinary.player(A).unwrap().hand.len(), 2);
    cast(&mut ordinary, spell, &mut First);
    assert_eq!(ordinary.player(A).unwrap().mana_pool.total(), 0);
    assert!(!ordinary.battlefield.contains(&egg));
    assert_eq!(ordinary.stack.len(), 1);
    // The current instant-only ability cannot fund the colored spell
    // during payment. With only generic mana it must not be offered.
    assert!(!compute_legal_actions(g, A).unwrap().iter().any(|action|
        matches!(action, LegalAction::CastSpell { spell_id, .. } if *spell_id == spell)
    ));
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    assert!(g.player(A).unwrap().hand.contains(&spell));
    assert!(g.stack.is_empty());
    assert!(g.battlefield.contains(&egg));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
}
struct Reveal {
    card: ObjectId,
    targets: Vec<Target>,
    seen: bool,
}
impl DecisionMaker for Reveal {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.description.starts_with("Reveal cards to splice") {
            assert!(c.candidates.iter().any(|o| o.legal && o.id == self.card));
            self.seen = true;
            vec![self.card]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        assert!(self.seen);
        self.targets.clone()
    }
}
fn splice(c: &Case) {
    let g = &mut game();
    let donor = if matches!(c.id, 24825 | 71897) {
        super::subject(&serde_json::json!({"route":"everdream","faces":["Everdream"]})).remove(0)
    } else {
        c.def.clone()
    };
    let carrier = creature(g, "First", 2, 5);
    let enemy = CardDefinitionBuilder::new(CardId::new(), "Second")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(1, 6))
        .build();
    let other = g.create_object_from_definition(&enemy, B, Zone::Battlefield);
    let mut targets = vec![];
    let mut effects = vec![Effect::gain_life(1)];
    let arcane = matches!(c.id, 31534 | 31772 | 54466 | 69236 | 69239 | 72417);
    if arcane || matches!(c.id, 21686 | 61899) {
        targets.push(Target::Object(carrier));
        effects = vec![if arcane {
            Effect::tap(ChooseSpec::target_creature())
        } else {
            Effect::destroy(ChooseSpec::target_creature())
        }];
        if arcane && c.id != 54466 {
            targets.push(Target::Object(other));
        }
    }
    match c.id {
        31534 => {
            for _ in 0..4 {
                g.create_object_from_definition(&enemy, A, Zone::Graveyard);
            }
        }
        31772 | 72417 => {
            let color = if c.id == 31772 {
                ironsmith::ColorSet::WHITE
            } else {
                ironsmith::ColorSet::BLUE
            };
            let payer = CardDefinitionBuilder::new(CardId::new(), "Cost")
                .card_types(vec![Creature])
                .color_indicator(color)
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            put(g, &payer);
        }
        69236 | 69239 => {
            for _ in 0..2 {
                let land = CardDefinitionBuilder::new(CardId::new(), "Volcanic peak")
                    .card_types(vec![Land])
                    .subtypes(vec![Subtype::Mountain])
                    .build();
                put(g, &land);
            }
        }
        21685 => {
            effects = vec![Effect::discard(2)];
            fund(g, "2u");
        }
        23263 | 23267 => {
            effects.push(Effect::untap_all(ObjectFilter::creature()));
            fund(g, "2ur");
        }
        61895 | 61898 | 61899 => {
            if c.id == 61898 {
                effects = vec![Effect::destroy_all(ObjectFilter::creature())];
            }
            fund(g, "3w");
        }
        54466 => {}
        _ => fund(g, "2u"),
    }
    let d = CardDefinitionBuilder::new(CardId::new(), "Arcane host")
        .card_types(vec![Instant])
        .subtypes(vec![Subtype::Arcane])
        .mana_cost(ManaCost::from_symbols(vec![Green]))
        .with_spell_effect(effects)
        .build();
    for _ in 0..3 {
        g.create_object_from_definition(&d, A, Zone::Library);
    }
    let host = g.create_object_from_definition(&d, A, Zone::Hand);
    let card = g.create_object_from_definition(&donor, A, Zone::Hand);
    let mut dm = Reveal {
        card,
        targets,
        seen: false,
    };
    fund(g, "g");
    cast(g, host, &mut dm);
    assert!(dm.seen);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].targets, dm.targets);
    assert_eq!(
        g.stack[0].spliced_cards,
        vec![g.object(card).unwrap().stable_id]
    );
    assert!(g.player(A).unwrap().hand.contains(&card));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    let copied = matches!(c.id, 21682 | 23263 | 61895 | 24825 | 71897);
    if copied {
        let spell = g.stack[0].object_id;
        let e = match c.id {
            24825 => {
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                StackEntry::new(s, A).with_targets(vec![Target::Object(spell)])
            }
            71897 => {
                let s = put(g, &c.def);
                let p = c
                    .def
                    .abilities
                    .iter()
                    .find_map(|a| match &a.kind {
                        AbilityKind::Activated(a) => Some(a.effects.clone()),
                        _ => None,
                    })
                    .unwrap();
                StackEntry::ability(s, A, p).with_targets(vec![Target::Object(spell)])
            }
            _ => StackEntry::ability(
                carrier,
                A,
                vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(spell), 1)],
            ),
        };
        g.push_to_stack(e);
        resolve(g);
        assert_eq!(g.stack.len(), 2);
    }
    resolve(g);
    assert_eq!(g.stack.len(), usize::from(copied));
    if copied {
        assert_eq!(g.player(A).unwrap().life, 21);
    }
    if matches!(c.id, 21686 | 61899 | 61898) {
        assert!(!g.battlefield.contains(&carrier));
    }
    match c.id {
        23263 | 23267 => {
            assert!(g.is_tapped(other) && g.is_goaded(other));
        }
        61895 | 61898 | 61899 => {
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.object(x).unwrap().subtypes.contains(&Subtype::Golem))
                    .count(),
                1
            );
        }
        21685 => {
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert!(!g.player(A).unwrap().hand.contains(&card));
            assert_eq!(g.player(A).unwrap().library.len(), 2);
        }
        54466 => {
            assert_eq!(g.player(B).unwrap().life, 25);
            assert!(g.is_tapped(carrier));
        }
        69236 | 69239 => {
            assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
            assert!(g.is_tapped(carrier));
        }
        31534 | 31772 | 72417 => {
            assert!(g.is_tapped(carrier));
        }
        _ => assert_eq!(g.player(A).unwrap().hand.len(), 2),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "self" => floor(c),
        "modifier" => modifier(c),
        "equipment" => equipment(c),
        "historical:egg" => egg(c),
        "splice" => splice(c),
        _ => unreachable!(),
    }
}
