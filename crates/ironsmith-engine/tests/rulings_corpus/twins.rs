//! Actual temporary copies, second-generation copies and delayed cleanup.
use super::*;
use ironsmith::{
    AbilityKind, ColorSet, DecisionMaker, StackEntry, Subtype, Target, TriggerQueue,
    UnifiedObjectSnapshot,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::{resolve_stack_entry_with, try_drain_pending_trigger_events},
    object::{AttachmentTarget, ObjectKind},
    rules::state_based::apply_state_based_actions_with,
    turn::execute_cleanup_step,
};
struct Pick(ObjectId, bool);
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        vec![Target::Object(self.0)]
    }
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.1
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id == Some(self.0))
        {
            return vec![o.index];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min)
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if !self.1 && c.min == 0 {
            return vec![];
        }
        assert!(c.candidates.iter().any(|o| o.legal && o.id == self.0));
        vec![self.0]
    }
}
fn card(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn enter(g: &mut GameState, d: &CardDefinition, pick: ObjectId, yes: bool) -> ObjectId {
    let hand = g.create_object_from_definition(d, A, Zone::Hand);
    let s = g.object(hand).unwrap().stable_id;
    let step = g
        .move_object_with_etb_processing_with_dm(hand, Zone::Battlefield, &mut Pick(pick, yes))
        .unwrap();
    assert!(!step.pending && step.programs.is_empty());
    let x = g.find_object_by_stable_id(s).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn resolve(g: &mut GameState, id: ObjectId, yes: bool) {
    resolve_stack_entry_with(g, &mut Pick(id, yes))
        .unwrap()
        .expect_complete();
}
fn spell(g: &mut GameState, d: &CardDefinition, targets: &[ObjectId]) -> StackEntry {
    let mut e = StackEntry::new(g.create_object_from_definition(d, A, Zone::Stack), A);
    e.targets = targets.iter().copied().map(Target::Object).collect();
    e
}
fn growth(g: &mut GameState, id: ObjectId) {
    let e = spell(g, &card("Giant Growth"), &[id]);
    g.push_to_stack(e);
    resolve(g, id, true);
}
fn etb(g: &mut GameState, source: ObjectId) {
    // EnterBattlefieldEvent::new alone is only an entry proposal. These
    // watchers need the notification from the committed move.
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|t| t.source == source);
    assert_eq!(q.entries.len(), 1, "paid copy trigger on entry");
    ironsmith::put_triggers_on_stack(g, &mut q).unwrap();
}
fn ability(g: &GameState, src: ObjectId, activated: bool) -> StackEntry {
    let (i, p) = g
        .current_abilities(src)
        .unwrap()
        .iter()
        .enumerate()
        .find_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if activated && !t.is_mana_ability() => {
                Some((i, t.effects.clone()))
            }
            AbilityKind::Triggered(t) if !activated => Some((i, t.effects.clone())),
            _ => None,
        })
        .expect("copy ability");
    StackEntry::ability(src, A, p).with_ability_index(i)
}
fn count(g: &GameState, id: ObjectId, activated: bool) -> usize {
    g.current_abilities(id)
        .unwrap()
        .iter()
        .filter(|a| match &a.kind {
            AbilityKind::Activated(_) => activated,
            AbilityKind::Triggered(_) => !activated,
            _ => false,
        })
        .count()
}
fn mana(g: &GameState, id: ObjectId) -> u32 {
    UnifiedObjectSnapshot::from_object(g.object(id).unwrap(), g).mana_value()
}
fn stats(g: &GameState, id: ObjectId, p: i32, t: i32) {
    assert_eq!(
        (g.current_power(id), g.current_toughness(id)),
        (Some(p), Some(t))
    );
}
fn pending(g: &mut GameState, src: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == src);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}
use ironsmith::{
    Ability, AttackTarget, AttackerDeclaration, CombatState, Effect, LegalAction, ManaCost,
    ManaSymbol, OptionalCostsPaid, StaticAbility, Step, Supertype,
    decisions::context::TargetsContext, game_loop::put_triggers_on_stack_with_dm,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn sample(k: &str, legend: bool) -> CardDefinition {
    let mut cost = vec![ManaSymbol::Generic(2), ManaSymbol::Blue];
    if k == "x" {
        cost.push(ManaSymbol::X);
    }
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Wizard])
        .power_toughness(PowerToughness::fixed(3, 4))
        .mana_cost(ManaCost::from_symbols(cost));
    if legend {
        b = b.supertypes(vec![Supertype::Legendary]);
    }
    if k == "entry" {
        b = b
            .with_ability(Ability::static_ability(
                StaticAbility::enters_with_counters(PLUS, 2),
            ))
            .with_etb(vec![Effect::gain_life(3)]);
    }
    if k == "kick" {
        b = b.kicker_mana(ManaCost::from_generic(1));
    }
    b.build()
}
fn step(g: &mut GameState, s: Step) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Combat
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn attack(g: &mut GameState, who: PlayerId, xs: &[ObjectId], pick: ObjectId) {
    let p = if who == A { B } else { A };
    g.turn.active_player = who;
    g.turn.priority_player = Some(who);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let ds = xs
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(p),
            }
        })
        .collect::<Vec<_>>();
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    g.refresh_continuous_state().unwrap();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    g.combat = Some(combat);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(pick, true)).unwrap();
}
fn activate_twin(g: &mut GameState, donor: ObjectId) {
    let action = |g: &GameState, p| {
        ironsmith::compute_legal_actions(g, p)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==donor))
    };
    g.remove_summoning_sickness(donor);
    g.refresh_continuous_state().unwrap();
    assert!(action(g, B).is_none());
    let a = action(g, A).expect("enchanted creature should have an activatable ability");
    super::myriad::act(g, A, a, &mut First).unwrap();
    assert!(g.is_tapped(donor));
    assert_eq!(g.stack.last().unwrap().controller, A);
}
fn create(g: &mut GameState, c: &Case, donor: ObjectId, src: ObjectId) {
    let k = c.scenario.as_str();
    let n = c.def.card.name.as_str();
    let mut targets = vec![Target::Object(donor)];
    match n {
        "Splinter Twin" => activate_twin(g, donor),
        "Mirror Mockery" => attack(g, if k == "blocked" { B } else { A }, &[donor], donor),
        "Flamerush Rider" => attack(g, A, &[src, donor], donor),
        "Flameshadow Conjuring" | "Minion Reflector" | "Inalla, Archmage Ritualist" => {
            g.player_mut(A).unwrap().mana_pool.add(
                ManaSymbol::Red,
                if n == "Flameshadow Conjuring" { 1 } else { 2 },
            );
            assert_eq!(g.stack.last().unwrap().object_id, src);
        }
        "God-Pharaoh's Gift" | "Helm of the Host" => {
            step(g, Step::BeginCombat);
            assert!(g.stack.last().unwrap().targets.is_empty());
        }
        "Hate Mirage" | "Mordor on the March" | "Nemesis Trap" | "Twinflame" => {
            if n == "Nemesis Trap" {
                let other =
                    g.create_object_from_definition(&sample("copy", false), B, Zone::Battlefield);
                attack(g, B, &[donor, other], donor);
            }
            if n == "Mordor on the March" {
                targets.clear();
            }
            let mut remove = None;
            if c.id == 30025 {
                let second = CardDefinitionBuilder::new(CardId::new(), "Invalidated")
                    .card_types(vec![CardType::Creature])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build();
                let x = g.create_object_from_definition(&second, B, Zone::Battlefield);
                targets.push(Target::Object(x));
                remove = Some(x);
            }
            g.push_to_stack(StackEntry::new(src, A).with_targets(targets));
            if let Some(x) = remove {
                g.move_object_by_effect(x, Zone::Exile).unwrap();
            }
        }
        "Saheeli Rai" => {
            let (i, p) = c
                .def
                .abilities
                .iter()
                .enumerate()
                .filter_map(|(i, a)| match &a.kind {
                    AbilityKind::Activated(t) => Some((i, t.effects.clone())),
                    _ => None,
                })
                .nth(1)
                .unwrap();
            g.push_to_stack(
                StackEntry::ability(src, A, p)
                    .with_ability_index(i)
                    .with_targets(targets),
            );
        }
        _ => {
            let trigger = matches!(n, "Séance" | "Felhide Spiritbinder" | "Rionya, Fire Dancer");
            if n == "Felhide Spiritbinder" {
                g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Red, 2);
            }
            g.push_to_stack(ability(g, src, !trigger).with_targets(targets));
        }
    }
    assert_eq!(g.stack.len(), 1);
    if matches!(c.id, 61910 | 32707 | 42403 | 44860) {
        g.move_object_by_effect(donor, Zone::Exile).unwrap();
    }
    if c.id == 42562 {
        g.move_object_by_effect(src, Zone::Graveyard).unwrap();
    }
    resolve(g, donor, true);
    g.refresh_continuous_state().unwrap();
}
pub(super) fn run(c: &Case) {
    let g = &mut game();
    let n = c.def.card.name.as_str();
    let k = c.scenario.as_str();
    let trap = n == "Nemesis Trap";
    let mirror = n == "Mirror Mockery";
    let twin = n == "Splinter Twin";
    let helm = n == "Helm of the Host";
    let gift = n == "God-Pharaoh's Gift";
    let rider = n == "Flamerush Rider";
    let minion = n == "Minion Reflector";
    let grave = matches!(
        n,
        "Feldon of the Third Path" | "Mordor on the March" | "Séance" | "God-Pharaoh's Gift"
    );
    let p = if trap || n == "Hate Mirage" || k == "blocked" {
        B
    } else {
        A
    };
    let paid_entry = matches!(
        n,
        "Flameshadow Conjuring" | "Minion Reflector" | "Inalla, Archmage Ritualist"
    );
    let watcher = paid_entry.then(|| g.create_object_from_definition(&c.def, A, Zone::Battlefield));
    if k == "late" {
        step(g, Step::End);
        assert!(g.stack.is_empty());
    }
    let sample = sample(k, matches!(c.id, 61915 | 30560));
    let donor = if k == "token" {
        g.create_token_object_from_definition(&sample, p, Zone::Battlefield)
    } else if k == "clone" || k == "gone" && matches!(c.id, 61910) {
        let base = g.create_object_from_definition(&sample, A, Zone::Battlefield);
        let x = enter(g, &card("Clone"), base, true);
        if p == B {
            g.set_current_controller(x, B).unwrap();
        }
        assert_eq!(g.current_name(x).as_deref(), Some("Witness"));
        x
    } else if let Some(id) = watcher {
        enter(g, &sample, id, true)
    } else {
        g.create_object_from_definition(
            &sample,
            p,
            if grave {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            },
        )
    };
    if let Some(src) = watcher {
        etb(g, src);
    }
    if k == "kick" {
        let mut paid = OptionalCostsPaid::from_costs(&sample.optional_costs);
        paid.pay_times(0, 1);
        g.object_mut(donor).unwrap().optional_costs_paid = paid;
        assert!(g.object(donor).unwrap().optional_costs_paid.was_kicked());
    }
    if !grave && matches!(k, "copy" | "token" | "clone" | "gone") {
        growth(g, donor);
        g.add_counters(donor, PLUS, 1).unwrap();
        g.refresh_continuous_state().unwrap();
        stats(g, donor, 7, 8);
    }
    let multiple = k == "double" || matches!(c.id, 23218 | 24146 | 70306);
    if multiple {
        g.create_object_from_definition(&card("Doubling Season"), A, Zone::Battlefield);
    }
    let def = if n.starts_with("Fable of the Mirror") {
        &c.faces[1]
    } else {
        &c.def
    };
    let src = watcher.unwrap_or_else(|| {
        g.create_object_from_definition(
            def,
            if k == "control" { B } else { A },
            if matches!(
                n,
                "Hate Mirage" | "Twinflame" | "Mordor on the March" | "Nemesis Trap"
            ) {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        )
    });
    if twin || mirror || helm {
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(donor)));
    }
    g.refresh_continuous_state().unwrap();
    create(g, c, donor, src);
    let ids = tokens(g)
        .into_iter()
        .filter(|id| *id != donor)
        .collect::<Vec<_>>();
    if c.id == 44860 {
        assert!(ids.is_empty());
        return;
    }
    assert_eq!(ids.len(), if multiple { 2 } else { 1 });
    let token = ids[0];
    let haste = !(trap || mirror || rider || n == "Séance");
    let artifact = matches!(n, "Feldon of the Third Path" | "Saheeli Rai");
    let spirit = n == "Séance";
    let legend = |g: &GameState, x| {
        g.current_supertypes(x)
            .unwrap()
            .contains(&Supertype::Legendary)
    };
    for &x in &ids {
        assert_eq!(g.current_name(x).as_deref(), Some("Witness"));
        assert_eq!(g.current_controller(x), Some(A));
        assert_eq!(mana(g, x), 3);
        assert_eq!(g.counter_count(x, PLUS), if k == "entry" { 2 } else { 0 });
        if gift {
            stats(g, x, 4, 4);
            assert_eq!(g.current_subtypes(x).unwrap(), vec![Subtype::Zombie]);
            assert_eq!(g.current_colors(x), Some(ColorSet::BLACK));
        } else {
            assert!(g.current_subtypes(x).unwrap().contains(&Subtype::Wizard));
            assert_eq!(
                g.current_subtypes(x).unwrap().contains(&Subtype::Spirit),
                spirit
            );
            if k == "entry" {
                stats(g, x, 5, 6)
            } else {
                stats(g, x, 3, 4)
            }
        }
        assert_eq!(
            g.current_card_types(x)
                .unwrap()
                .contains(&CardType::Artifact),
            artifact
        );
        assert_eq!(
            g.current_card_types(x)
                .unwrap()
                .contains(&CardType::Enchantment),
            n == "Felhide Spiritbinder"
        );
        assert_eq!(g.object_has_ability(x, &StaticAbility::haste()), haste);
        assert_eq!(g.is_tapped(x), rider);
        assert!(!g.creature_attacked_this_turn(x));
        assert_eq!(
            g.combat
                .as_ref()
                .is_some_and(|s| s.attackers.iter().any(|a| a.creature == x)),
            rider
        );
        if twin {
            assert_eq!(count(g, x, true), 0);
            assert!(!g.object(x).unwrap().optional_costs_paid.was_kicked());
        }
    }
    if c.id == 61915 {
        assert!(legend(g, token) && legend(g, donor));
        let specs = ironsmith::rules::state_based::get_legend_rule_specs(g);
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].0, A);
        assert!(specs[0].1.legends.contains(&donor) && specs[0].1.legends.contains(&token));
        for keep in [donor, token] {
            let mut trial = g.clone();
            ironsmith::rules::state_based::apply_legend_rule_choice(&mut trial, keep).unwrap();
            assert_eq!(trial.battlefield.contains(&donor), keep == donor);
            assert_eq!(trial.battlefield.contains(&token), keep == token);
            if keep == token {
                assert_eq!(trial.player(A).unwrap().graveyard.len(), 1);
            }
        }
        return;
    }
    if k == "blocked" {
        let attacker = if trap {
            // Another attacker must still be present when the target was exiled.
            g.combat
                .as_ref()
                .unwrap()
                .attackers
                .iter()
                .find(|a| a.creature != donor)
                .unwrap()
                .creature
        } else {
            donor
        };
        g.turn.step = Some(Step::DeclareBlockers);
        let mut state = g.combat.take().unwrap();
        ironsmith::combat_state::declare_blockers(g, &mut state, vec![(token, attacker)]).unwrap();
        assert!(ironsmith::combat_state::is_blocked(&state, attacker));
        g.combat = Some(state);
    }
    if k == "entry" {
        assert_eq!(pending(g, token), 1);
        resolve(g, token, true);
        assert_eq!(g.player(A).unwrap().life, 23);
    }
    if gift {
        assert!(!g.player(A).unwrap().graveyard.contains(&donor));
        execute_cleanup_step(g);
        assert!(!g.object_has_ability(token, &StaticAbility::haste()));
        return;
    }
    let second = if k == "second" {
        if n == "Feldon of the Third Path" {
            g.move_object_by_effect(donor, Zone::Exile).unwrap();
        }
        let y = enter(g, &card("Clone"), token, true);
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_name(y).as_deref(), Some("Witness"));
        stats(g, y, 3, 4);
        assert_eq!(
            g.object_has_ability(y, &StaticAbility::haste()),
            minion || matches!(c.id, 22339 | 36723 | 70306)
        );
        assert_eq!(
            g.current_card_types(y)
                .unwrap()
                .contains(&CardType::Artifact),
            artifact
        );
        assert_eq!(
            g.current_subtypes(y).unwrap().contains(&Subtype::Spirit),
            spirit
        );
        if n.starts_with("Jaxis") {
            assert_eq!(count(g, token, false), 1);
            assert_eq!(count(g, y, false), 0);
        }
        if c.id == 30560 {
            assert!(legend(g, donor));
            assert!(!legend(g, token) && !legend(g, y));
            apply_state_based_actions_with(g, &mut First).unwrap();
            assert!(g.battlefield.contains(&donor));
        }
        Some(y)
    } else {
        None
    };
    if k == "transfer" {
        g.set_current_controller(token, B).unwrap();
        assert_eq!(g.current_controller(token), Some(B));
    }
    if matches!(c.id, 61912 | 42568) {
        for x in [src, donor] {
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
    }
    if k == "late" {
        assert!(g.stack.is_empty());
        execute_cleanup_step(g);
        g.turn.turn_number += 1;
        g.turn.active_player = B;
        assert!(g.battlefield.contains(&token));
    }
    step(
        g,
        if rider || mirror {
            Step::EndCombat
        } else {
            Step::End
        },
    );
    if helm {
        assert!(g.stack.is_empty());
        execute_cleanup_step(g);
        assert!(g.battlefield.contains(&token));
        assert!(g.object_has_ability(token, &StaticAbility::haste()));
    } else {
        assert!(!g.stack.is_empty(), "missing delayed cleanup");
        if k == "counter" {
            g.stack.pop();
            assert!(g.stack.is_empty());
            execute_cleanup_step(g);
            g.turn.turn_number += 1;
            g.turn.active_player = B;
            step(g, Step::End);
            assert!(g.stack.is_empty());
            assert!(g.battlefield.contains(&token));
            assert!(g.object_has_ability(token, &StaticAbility::haste()));
            return;
        }
        for _ in 0..4 {
            if g.stack.is_empty() {
                break;
            }
            resolve(g, token, true);
        }
        assert!(g.stack.is_empty());
        // Removing a token via sacrifice is distinct from exiling it.
        let mut pending = TriggerQueue::new();
        try_drain_pending_trigger_events(g, &mut pending).unwrap();
        let sacrifices = minion
            || n.starts_with("Fable of the Mirror")
            || matches!(
                n,
                "Kiki-Jiki, Mirror Breaker"
                    | "Jaxis, the Troublemaker"
                    | "Feldon of the Third Path"
                    | "Orthion, Hero of Lavabrink"
            );
        for x in ids {
            assert!(!g.battlefield.contains(&x));
            assert_eq!(
                g.turn_store
                    .turn_history
                    .permanent_was_sacrificed_this_turn(x),
                sacrifices,
                "cleanup method"
            );
        }
    }
    if let Some(y) = second {
        assert_eq!(g.battlefield.contains(&y), !minion);
    }
}
