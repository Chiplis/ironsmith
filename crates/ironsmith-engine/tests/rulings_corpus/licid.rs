//! Distinguish an attachment's characteristics from the original creature card.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    DecisionMaker, LegalAction, ManaCost, ManaSymbol, StackEntry, Step, Subtype, Target,
    TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget::Object,
    special_actions::{SpecialAction, TurnFaceUpMethod, can_perform, perform},
};
fn fixture(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
#[derive(Default)]
struct Pick(Option<ObjectId>);
impl DecisionMaker for Pick {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        2.min(c.max).max(c.min)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|v| v.legal)
            .map(|v| v.id)
            .take(c.min.max(1))
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|v| v.legal)
            .map(|v| v.index)
            .take(c.min.max(1))
            .collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(id) = self.0.take() {
            assert!(
                c.requirements[0]
                    .legal_targets
                    .contains(&Target::Object(id))
            );
            vec![Target::Object(id)]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Pick::default())
        .unwrap()
        .expect_complete();
}
fn enqueue(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn announce(g: &mut GameState, x: ObjectId, target: Option<ObjectId>) {
    g.turn.priority_player = Some(A);
    let action = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .expect("activation must be offered");
    act(g, A, action, &mut Pick(target)).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, x);
}
fn activate(g: &mut GameState, x: ObjectId, target: Option<ObjectId>) {
    announce(g, x, target);
    resolve(g);
}
fn cast(g: &mut GameState, x: ObjectId, target: Option<ObjectId>) {
    g.turn.priority_player = Some(A);
    let action = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .expect("spell must be legal");
    act(g, A, action, &mut Pick(target)).unwrap();
    if let Some(t) = target {
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(t)]);
    }
}
fn licid(c: &Case) {
    let key = c.scenario.as_str();
    let mut g = game();
    let (d, cost, end) = match c.name.as_str() {
        "Devout Harpist" => (fixture("Gliding Licid"), "u", "u"),
        "Dominating Licid" => (c.def.clone(), "1uu", "u"),
        "Quickening Licid" => (c.def.clone(), "1w", "w"),
        "Stinging Licid" => (c.def.clone(), "1u", "u"),
        "Transmogrifying Licid" => (c.def.clone(), "1", "1"),
        "Leeching Licid" | "Corrupting Licid" => (c.def.clone(), "b", "b"),
        "Enraging Licid" | "Convulsing Licid" => (c.def.clone(), "r", "r"),
        "Nurturing Licid" | "Tempting Licid" => (c.def.clone(), "g", "g"),
        "Calming Licid" => (c.def.clone(), "w", "w"),
        "Gliding Licid" => (c.def.clone(), "u", "u"),
        _ => unreachable!(),
    };
    let host = if key == "expire" {
        let land = g.create_object_from_definition(&fixture("Mutavault"), A, Zone::Battlefield);
        fund(&mut g, "1");
        activate(&mut g, land, None);
        land
    } else {
        creature(&mut g, "Host", 2, 3)
    };
    let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let stable = g.object(x).unwrap().stable_id;
    let original = g.current_card_types(x).unwrap();
    assert!(original.contains(&CardType::Creature));
    let harp = if key == "harpist" {
        g.create_object_from_definition(&fixture("Glorious Anthem"), A, Zone::Battlefield);
        let h = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.remove_summoning_sickness(h);
        assert!(
            !ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==h))
        );
        Some(h)
    } else {
        None
    };
    g.remove_summoning_sickness(x);
    fund(&mut g, cost);
    activate(&mut g, x, Some(host));
    g.refresh_continuous_state().unwrap();
    assert_eq!(
        g.current_card_types(x).unwrap(),
        vec![CardType::Enchantment]
    );
    assert_eq!(g.current_subtypes(x).unwrap(), vec![Subtype::Aura]);
    assert_eq!(g.object(x).unwrap().attached_to, Some(Object(host)));
    if key == "artifact" {
        let types = g.current_card_types(host).unwrap();
        assert!(types.contains(&CardType::Creature) && types.contains(&CardType::Artifact));
        assert_eq!(g.current_power(host), Some(3));
    }
    if let Some(h) = harp {
        activate(&mut g, h, Some(x));
    }
    if key == "expire" {
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::Cleanup);
        ironsmith::turn::execute_cleanup_step(&mut g);
        assert!(
            !g.current_card_types(host)
                .unwrap()
                .contains(&CardType::Creature)
        );
        ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut First).unwrap();
    }
    if matches!(key, "expire" | "harpist") {
        assert!(
            g.players[0]
                .graveyard
                .contains(&g.find_object_by_stable_id(stable).unwrap())
        );
        assert!(g.battlefield.contains(&host));
        return;
    }
    if key == "clear" {
        let clear = g.create_object_from_definition(&fixture("Clear"), A, Zone::Hand);
        fund(&mut g, "1w");
        cast(&mut g, clear, Some(x));
        let mut control = g.clone();
        resolve(&mut control);
        assert!(!control.battlefield.contains(&x));
    }
    let end_action = SpecialAction::PerformRepeatableManaPaymentAction { action_index: 0 };
    g.turn.priority_player = Some(A);
    assert!(can_perform(&end_action, &g, A, &mut First).is_err());
    fund(&mut g, end);
    let before = g.stack.len();
    perform(end_action, &mut g, A, &mut First).unwrap();
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.stack.len(), before);
    assert_eq!(g.players[0].mana_pool.total(), 0);
    assert_eq!(g.current_card_types(x).unwrap(), original);
    assert!(g.current_subtypes(x).unwrap().contains(&Subtype::Licid));
    // Ending the effect changes types immediately. Becoming unattached
    // follows as a state-based action before the next priority window.
    ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut First).unwrap();
    assert!(g.object(x).unwrap().attached_to.is_none());
    assert!(g.battlefield.contains(&x));
    if key == "clear" {
        resolve(&mut g);
        assert!(g.stack.is_empty() && g.battlefield.contains(&x));
    }
}
fn flash(c: &Case) {
    // The historical permission exception is obsolete. Current Oracle checks
    // timing, irrespective of the source of permission (see licid_findings.md).
    // Main phase control, flash via the card, flash via Leyline.
    for (late, other) in [(false, false), (true, false), (true, true)] {
        let mut g = game();
        if other {
            g.create_object_from_definition(
                &fixture("Leyline of Anticipation"),
                A,
                Zone::Battlefield,
            );
        }
        let (cost, target) = match c.name.as_str() {
            "Necromancy" => {
                g.create_object_from_definition(&fixture("Grizzly Bears"), A, Zone::Graveyard);
                ("2b", None)
            }
            "Parapet" => ("1w", None),
            "Relic Ward" => (
                "1w",
                Some(g.create_object_from_definition(&fixture("Sol Ring"), A, Zone::Battlefield)),
            ),
            name => (
                match name {
                    "Armor of Thorns" => "1g",
                    "Lightning Reflexes" => "1r",
                    "Spider Climb" => "g",
                    "Grave Servitude" => "1b",
                    "Mystic Veil" | "Soar" => "1u",
                    "Ward of Lights" => "ww",
                    _ => unreachable!(),
                },
                Some(creature(&mut g, "Host", 3, 4)),
            ),
        };
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let stable = g.object(id).unwrap().stable_id;
        if late {
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
        }
        fund(&mut g, cost);
        cast(&mut g, id, target);
        resolve(&mut g);
        enqueue(&mut g);
        if !g.stack.is_empty() {
            resolve(&mut g);
        }
        let x = g.find_object_by_stable_id(stable).unwrap();
        assert!(g.battlefield.contains(&x));
        if c.name == "Necromancy" {
            assert!(g.object(x).unwrap().attached_to.is_some());
        }
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::Cleanup);
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::generate_and_queue_step_triggers(&mut g, &mut q);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        if !g.stack.is_empty() {
            resolve(&mut g);
        }
        let after = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            g.players[0].graveyard.contains(&after),
            late,
            "late={late}, Leyline={other}"
        );
        assert_eq!(g.battlefield.contains(&after), !late);
    }
}
fn instant(g: &mut GameState, name: &str, x: ObjectId) {
    let src = g.create_object_from_definition(&fixture(name), B, Zone::Stack);
    g.push_to_stack(StackEntry::new(src, B).with_targets(vec![Target::Object(x)]));
    resolve(g);
}
fn mask_trial(c: &Case, key: &str, d: &CardDefinition, payment: &str, legal: bool) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let card = g.create_object_from_definition(d, A, Zone::Hand);
    let st = g.object(card).unwrap().stable_id;
    g.create_object_from_definition(&fixture("Island"), A, Zone::Library);
    fund(&mut g, payment);
    announce(&mut g, src, None);
    let entry = g.stack.last().unwrap();
    assert_eq!(entry.x_value, Some(2), "Mask activation must announce X=2");
    let budget = entry.activation_mana_budget.clone();
    assert_eq!(
        budget.units.iter().sum::<u32>(),
        2,
        "lost Mask activation payment"
    );
    assert_eq!(
        budget.can_pay(d.card.mana_cost.as_ref().unwrap()),
        legal,
        "Mask eligibility mismatch for {payment}"
    );
    resolve(&mut g);
    assert_eq!(g.players[0].mana_pool.total(), 0);
    if !legal {
        assert!(g.stack.is_empty() && g.players[0].hand.contains(&card));
        return;
    }
    let spell = g.find_object_by_stable_id(st).unwrap();
    assert_eq!(
        g.stack.last().expect("Mask must cast a spell").object_id,
        spell
    );
    assert!(g.is_face_down(spell));
    assert!(g.physical_card_viewable_by(spell, A) && !g.physical_card_viewable_by(spell, B));
    if key == "counter" {
        instant(&mut g, "Counterspell", spell);
        assert!(
            g.stack.is_empty()
                && g.players[0]
                    .graveyard
                    .contains(&g.find_object_by_stable_id(st).unwrap())
        );
        return;
    }
    let up = |permanent_id| SpecialAction::TurnFaceUp {
        permanent_id,
        method: TurnFaceUpMethod::TurnFaceUpAbility,
    };
    g.turn.priority_player = Some(A);
    assert!(can_perform(&up(spell), &g, A, &mut First).is_err());
    resolve(&mut g);
    enqueue(&mut g);
    let x = g.find_object_by_stable_id(st).unwrap();
    assert!(g.battlefield.contains(&x) && g.is_face_down(x));
    assert!(g.physical_card_viewable_by(x, A) && !g.physical_card_viewable_by(x, B));
    assert!(
        g.stack.is_empty() && g.chosen_creature_type(x).is_none() && g.players[0].hand.is_empty()
    );
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(2), Some(2))
    );
    assert!(g.current_subtypes(x).unwrap().is_empty() && g.current_colors(x).unwrap().is_empty());
    assert!(g.current_abilities(x).unwrap().is_empty() && g.object(x).unwrap().mana_cost.is_none());
    assert_eq!(
        ironsmith::UnifiedObjectSnapshot::from_object_id(&g, x)
            .unwrap()
            .mana_value(),
        0
    );
    let n = g.current_name(x).unwrap();
    assert!(n.is_empty() || n == ironsmith::object::FACE_DOWN_DISPLAY_NAME);
    if key == "leave" {
        let _ = g.move_object_by_effect(src, Zone::Exile);
        assert!(!g.battlefield.contains(&src));
    }
    g.turn.priority_player = Some(A);
    if key == "morph" {
        let mut forced = g.clone();
        instant(&mut forced, "Frost Breath", x);
        assert!(forced.is_tapped(x) && !forced.is_face_down(x));
        fund(&mut g, "1u");
        perform(up(x), &mut g, A, &mut First).unwrap();
        assert!(!g.is_face_down(x));
        return;
    }
    if key == "manual" {
        let t = g.create_object_from_definition(&fixture("Terror"), B, Zone::Stack);
        g.push_to_stack(StackEntry::new(t, B).with_targets(vec![Target::Object(x)]));
        fund(&mut g, "1b");
        for method in [
            TurnFaceUpMethod::TurnFaceUpAbility,
            TurnFaceUpMethod::PrintedManaCost,
        ] {
            assert!(
                can_perform(
                    &SpecialAction::TurnFaceUp {
                        permanent_id: x,
                        method
                    },
                    &g,
                    A,
                    &mut First
                )
                .is_err()
            );
        }
        assert!(g.is_face_down(x));
        resolve(&mut g);
        assert!(
            g.players[0]
                .graveyard
                .contains(&g.find_object_by_stable_id(st).unwrap())
        );
        return;
    }
    instant(&mut g, "Frost Breath", x);
    enqueue(&mut g);
    assert!(g.is_tapped(x) && !g.is_face_down(x));
    assert!(
        g.stack.is_empty() && g.players[0].hand.is_empty() && g.chosen_creature_type(x).is_none()
    );
}
fn mask(c: &Case, key: &str) {
    use ManaSymbol::*;
    match key {
        "cost" => {
            for (pips, legal) in [
                (vec![vec![Blue], vec![Blue]], true),
                (vec![vec![Generic(1)], vec![Blue]], true),
                (vec![vec![Generic(2)]], true),
                (vec![vec![White, Blue]; 2], true),
                (vec![vec![Generic(2)], vec![Blue]], false),
                (vec![vec![Green]], false),
            ] {
                let d = CardDefinitionBuilder::new(CardId::new(), "Candidate")
                    .card_types(vec![CardType::Creature])
                    .power_toughness(PowerToughness::fixed(3, 4))
                    .mana_cost(ManaCost::from_pips(pips))
                    .build();
                mask_trial(c, key, &d, "uu", legal);
            }
        }
        "enter" | "flip" => {
            for n in ["Metallic Mimic", "Wall of Omens"] {
                mask_trial(c, key, &fixture(n), "ww", true);
            }
        }
        "manual" => mask_trial(c, key, &fixture("Black Knight"), "bb", true),
        "morph" => mask_trial(c, key, &fixture("Willbender"), "uu", true),
        _ => mask_trial(c, key, &fixture("Grizzly Bears"), "gg", true),
    }
}
pub(super) fn run(c: &Case) {
    if let Some(key) = c.scenario.strip_prefix("mask:") {
        mask(c, key)
    } else if c.scenario == "flash" {
        flash(c)
    } else {
        licid(c)
    }
}
