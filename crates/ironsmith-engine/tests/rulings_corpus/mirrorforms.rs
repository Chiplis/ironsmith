//! Extra copy cases with independent entry, announcement, and cleanup checks.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, LegalAction,
    StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, UnifiedObjectSnapshot,
    combat_state::is_attacking,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::{apply_state_based_actions_with, get_legend_rule_specs},
    turn::execute_cleanup_step,
};
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    choice: Option<ObjectId>,
    target: Option<Target>,
    decline: bool,
}
impl Pick {
    fn choose(x: ObjectId) -> Self {
        Self {
            choice: Some(x),
            ..Default::default()
        }
    }
    fn target(t: Target) -> Self {
        Self {
            target: Some(t),
            ..Default::default()
        }
    }
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(id) = self.choice
            && c.candidates.iter().any(|v| v.legal && v.id == id)
        {
            return vec![id];
        }
        First.decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target.clone() {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(v) = c.options.iter().find(|v| {
            v.legal
                && if self.decline {
                    v.description == "Don't copy"
                } else {
                    self.choice.is_some() && v.object_id == self.choice
                }
        }) {
            return vec![v.index];
        }
        First.decide_options(g, c)
    }
}
fn d(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn add(g: &mut GameState, n: &str, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&d(n), p, BF)
}
fn same(g: &GameState, x: ObjectId, n: &str) {
    assert_eq!(g.current_name(x).as_deref(), Some(n));
}
fn resolve(g: &mut GameState, mut dm: Pick) {
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    resolve(g, Pick::default())
}
fn play(g: &mut GameState, def: &CardDefinition, ts: &[ObjectId], dm: Pick) -> ObjectId {
    let x = g.create_object_from_definition(def, A, Zone::Stack);
    let key = g.object(x).unwrap().stable_id;
    let mut e = StackEntry::new(x, A);
    e.targets = ts.iter().copied().map(Target::Object).collect();
    if ts.len() > 1 {
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            def.spell_effect.as_ref().unwrap(),
            A,
            Some(x),
            None,
        );
        e.target_assignments =
            ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
    resolve(g, dm);
    g.find_object_by_stable_id(key).unwrap()
}
fn boost(g: &mut GameState, x: ObjectId) {
    play(g, &d("Giant Growth"), &[x], Pick::default());
}
fn clone_of(g: &mut GameState, x: ObjectId) -> ObjectId {
    let y = play(g, &d("Clone"), &[], Pick::choose(x));
    assert_eq!(g.current_name(y), g.current_name(x));
    y
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, n: usize, t: Option<Target>) {
    q.entries.retain(|v| v.source == x);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            target: t,
            ..Default::default()
        },
    )
    .unwrap();
}
fn step(g: &mut GameState, s: Step) -> TriggerQueue {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn atk(g: &mut GameState, x: ObjectId, t: Target) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.remove_summoning_sickness(x);
    g.refresh_continuous_state().unwrap();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    ironsmith::apply_attacker_declarations(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    g.combat = Some(combat);
    stack(g, q, x, 1, Some(t));
}
fn activate(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
}
fn pay(g: &mut GameState, x: ObjectId, mut dm: Pick) {
    g.turn.priority_player = Some(A);
    let a = activate(g, x).expect("legal activation");
    act(g, A, a, &mut dm).unwrap();
}
fn count(g: &GameState, x: ObjectId, active: bool) -> usize {
    g.current_abilities(x)
        .unwrap()
        .iter()
        .filter(|a| match &a.kind {
            AbilityKind::Activated(_) => active,
            AbilityKind::Triggered(_) => !active,
            _ => false,
        })
        .count()
}
fn legend(g: &mut GameState, x: ObjectId, y: ObjectId) {
    let s = get_legend_rule_specs(g);
    assert_eq!(s.len(), 1);
    assert!(s[0].1.legends.contains(&x) && s[0].1.legends.contains(&y));
    ironsmith::rules::state_based::apply_legend_rule_choice(g, y).unwrap();
    assert_eq!(g.players[0].graveyard.len(), 1);
}
fn mirror(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, BF);
    let (name, ty) = match c.id {
        42618 => ("Adaptive Automaton", Subtype::Construct),
        42619 => ("Isamaru, Hound of Konda", Subtype::Dog),
        42620 => ("Llanowar Elves", Subtype::Elf),
        42622 | 42623 => ("Spirit of the Hearth", Subtype::Cat),
        _ => ("Runeclaw Bear", Subtype::Bear),
    };
    let y = if c.id == 42619 {
        g.create_object_from_definition(
            &subject(&json!({"route":"isamaru-hound-of-konda","faces":[name]})).remove(0),
            A,
            BF,
        )
    } else {
        add(&mut g, name, A)
    };
    if c.id == 42618 {
        // Give the donor its own unrelated, valid choice. The Mirror's
        // Construct choice must not become the copied anthem's choice.
        g.set_chosen_creature_type(y, Subtype::Elf);
        assert_eq!(g.current_power(y), Some(2));
    }
    let v = if c.id == 42621 {
        clone_of(&mut g, y)
    } else {
        y
    };
    if c.id == 42626 {
        boost(&mut g, v);
        g.tap(v);
        g.add_counters(v, P, 2).unwrap();
    }
    fund(&mut g, "1");
    if c.id == 42624 {
        assert!(activate(&g, x).is_none());
    }
    g.set_chosen_creature_type(x, ty);
    if c.id == 42620 {
        g.set_summoning_sick(x);
    }
    pay(&mut g, x, Pick::target(Target::Object(v)));
    if matches!(c.id, 42622 | 42623) {
        let cat = add(&mut g, "Temur Sabertooth", A);
        fund(&mut g, "1");
        pay(&mut g, x, Pick::target(Target::Object(cat)));
        pop(&mut g);
        same(&g, x, "Temur Sabertooth");
        if c.id == 42622 {
            let other = add(&mut g, "Runeclaw Bear", A);
            fund(&mut g, "1g");
            pay(&mut g, x, Pick::default());
            resolve(&mut g, Pick::choose(other));
            assert!(!g.battlefield.contains(&other));
            assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
        }
    }
    pop(&mut g);
    same(&g, x, name);
    assert!(
        g.current_has_card_type(x, CardType::Creature)
            && g.current_has_card_type(x, CardType::Artifact)
    );
    match c.id {
        42618 => {
            let w = add(&mut g, "Runeclaw Bear", A);
            assert_eq!(g.current_power(w), Some(2));
            assert_eq!(g.current_power(y), Some(2));
        }
        42619 => {
            legend(&mut g, x, y);
            return;
        }
        42620 => {
            assert!(g.is_summoning_sick(x));
            let mut attack = g.clone();
            attack.turn.phase = Phase::Combat;
            attack.turn.step = Some(Step::DeclareAttackers);
            assert!(!super::myriad::attacks(&attack, &[(x, B)]));
            attack.remove_summoning_sickness(x);
            assert!(super::myriad::attacks(&attack, &[(x, B)]));
            assert!(
                !ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
            );
        }
        42622 => assert!(g.object_has_ability(x, &StaticAbility::indestructible())),
        42625 => {
            let z = clone_of(&mut g, x);
            assert!(g.current_has_card_type(z, CardType::Artifact));
        }
        42626 => {
            assert!(!g.is_tapped(x));
            assert_eq!(g.counter_count(x, P), 0);
            assert_eq!(g.current_power(x), Some(2));
        }
        42627 => assert_eq!(count(&g, x, true), 0),
        _ => {}
    }
    execute_cleanup_step(&mut g);
    same(&g, x, &c.name);
}
fn thief(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, BF);
    let n = match c.id {
        32215 => "Archfiend of Despair",
        32216 => "Goblin Guide",
        32220 => "Wall of Omens",
        32221 => "Gideon Jura",
        _ => "Runeclaw Bear",
    };
    let y = match c.id {
        32217 => {
            let defs = subject(
                &json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
            );
            for f in &defs {
                g.register_linked_face_definition(f);
            }
            let y = g.create_object_from_definition(&defs[0], B, BF);
            assert!(g.transform_permanent(y).unwrap());
            y
        }
        32218 => {
            let z = add(&mut g, n, B);
            clone_of(&mut g, z)
        }
        32221 => {
            let z = add(&mut g, n, A);
            let p = g
                .current_abilities(z)
                .unwrap()
                .iter()
                .filter_map(|a| {
                    if let AbilityKind::Activated(t) = &a.kind {
                        Some(t.effects.clone())
                    } else {
                        None
                    }
                })
                .last()
                .unwrap();
            g.push_to_stack(StackEntry::ability(z, A, p));
            pop(&mut g);
            assert!(g.current_is_creature(z));
            z
        }
        _ => add(&mut g, n, B),
    };
    let owner = g.object(y).unwrap().owner;
    let st = g.object(y).unwrap().stable_id;
    let wanted = g.current_name(y).unwrap();
    if c.id == 32214 {
        g.tap(y);
        g.add_counters(y, P, 2).unwrap();
        boost(&mut g, y);
    }
    if c.id == 32219 {
        play(
            &mut g,
            &subject(&json!({"route":"woodcutter-s-grit","faces":["Woodcutter's Grit"]})).remove(0),
            &[x],
            Pick::default(),
        );
    }
    atk(&mut g, x, Target::Object(y));
    pop(&mut g);
    assert!(g.exile.contains(&g.find_object_by_stable_id(st).unwrap()));
    same(&g, x, &wanted);
    match c.id {
        32214 => {
            assert_eq!(g.current_power(x), Some(2));
            assert_eq!(g.counter_count(x, P), 0);
        }
        32216 => {
            assert_eq!(count(&g, x, false), 1);
            assert!(!pending(&mut g).entries.iter().any(|e| e.source == x));
        }
        32217 => {
            assert_eq!(
                UnifiedObjectSnapshot::from_object_id(&g, x)
                    .unwrap()
                    .mana_value(),
                0
            );
            assert!(!g.transform_permanent(x).unwrap());
        }
        32219 => {
            assert_eq!(g.current_power(x), Some(5));
            assert!(g.object_has_ability(x, &StaticAbility::hexproof()));
        }
        32220 => {
            assert!(is_attacking(g.combat.as_ref().unwrap(), x));
            assert!(g.object_has_ability(x, &StaticAbility::defender()));
        }
        32221 => {
            assert!(!g.current_is_creature(x));
            assert_eq!(g.counter_count(x, CounterType::Loyalty), 0);
            apply_state_based_actions_with(&mut g, &mut First).unwrap();
            assert!(!g.battlefield.contains(&x));
            return;
        }
        _ => {}
    }
    if matches!(c.id, 32215 | 32217) {
        g.combat = None;
        let mut q = step(&mut g, Step::End);
        assert_eq!(q.entries.len(), if c.id == 32215 { 2 } else { 1 });
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        for _ in 0..2 {
            if !g.stack.is_empty() {
                pop(&mut g);
            }
        }
        let returned = g.find_object_by_stable_id(st).unwrap();
        assert!(g.battlefield.contains(&returned));
        assert_eq!(g.current_controller(returned), Some(owner));
        if c.id == 32217 {
            same(&g, returned, "Delver of Secrets");
        }
        same(&g, x, &wanted);
        execute_cleanup_step(&mut g);
        same(&g, x, &c.name);
    }
}
fn upkeep(g: &mut GameState, x: ObjectId, y: ObjectId) {
    let q = step(g, Step::Upkeep);
    stack(g, q, x, 1, Some(Target::Object(y)));
    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(y)]);
}
fn essence(c: &Case) {
    let mut g = game();
    let witness = add(&mut g, "Runeclaw Bear", B);
    let proto = if c.id == 21437 {
        Some(add(&mut g, "Cryptoplasm", A))
    } else {
        None
    };
    let s = g.create_object_from_definition(&c.def, A, BF);
    if let Some(x) = proto {
        upkeep(&mut g, x, s);
        pop(&mut g);
        same(&g, x, &c.name);
        assert_eq!(count(&g, x, false), 1);
        g.move_object_by_effect(s, Zone::Exile).unwrap();
    }
    if c.id == 21434 {
        g.tap(s);
        boost(&mut g, s);
        g.add_counters(s, P, 2).unwrap();
        play(&mut g, &d("Giant Strength"), &[s], Pick::default());
    }
    if c.id == 21435 {
        add(&mut g, "Urabrask the Hidden", B);
    }
    if c.id == 21440 {
        play(&mut g, &d("Gather Specimens"), &[], Pick::default());
    }
    for n in match c.id {
        21436 => vec!["Clone"],
        21439 | 21440 => vec!["Diregraf Ghoul", "Phantom Nishoba"],
        _ => vec!["Lone Missionary"],
    } {
        let x = if c.id == 21440 {
            let h = g.create_object_from_definition(&d(n), B, Zone::Stack);
            let stable = g.object(h).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(h, B));
            pop(&mut g);
            let entered = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(g.current_controller(entered), Some(A), "Gather Specimens");
            entered
        } else {
            play(&mut g, &d(n), &[], Pick::choose(witness))
        };
        same(&g, x, &c.name);
        assert_eq!(g.current_controller(x), Some(A));
        assert_eq!(g.current_power(x), Some(6));
        assert_eq!(g.counter_count(x, P), 0);
        assert!(g.object(x).unwrap().attachments.is_empty());
        assert_eq!(g.is_tapped(x), c.id == 21435);
        assert_eq!(count(&g, x, false), usize::from(c.id == 21437));
        assert!(!pending(&mut g).entries.iter().any(|e| e.source == x));
    }
    let opp = g.create_object_from_definition(&d("Wall of Omens"), B, Zone::Hand);
    if c.id != 21440 {
        let z = g.move_object_by_effect(opp, BF).unwrap();
        same(&g, z, "Wall of Omens");
    }
}
fn invocation(c: &Case) {
    let mut g = game();
    if c.id == 21445 {
        let x = play(
            &mut g,
            &c.def,
            &[],
            Pick {
                decline: true,
                ..Default::default()
            },
        );
        same(&g, x, &c.name);
        let q = step(&mut g, Step::Upkeep);
        stack(&mut g, q, x, 0, None);
        return;
    }
    let n = match c.id {
        21443 => "Illusions of Grandeur",
        21449 => "Giant Strength",
        21451 => "Mana Bloom",
        _ => "Glorious Anthem",
    };
    let mut y = add(&mut g, n, A);
    let host = if c.id == 21449 {
        let z = add(&mut g, "Slippery Bogle", B);
        assert!(g.attach_object_to_target(y, AttachmentTarget::Object(z)));
        Some(z)
    } else {
        None
    };
    if c.id == 21450 {
        y = play(&mut g, &c.def, &[], Pick::choose(y));
        same(&g, y, n);
    }
    let x = play(&mut g, &c.def, &[], Pick::choose(y));
    same(&g, x, n);
    if let Some(z) = host {
        assert_eq!(
            g.object(x).unwrap().attached_to,
            Some(AttachmentTarget::Object(z))
        );
        assert_eq!(g.current_power(z), Some(5));
    }
    match c.id {
        21443 => {
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            pop(&mut g);
            assert_eq!(g.players[0].life, 40);
            let z = add(&mut g, "Paradox Zone", A);
            let w = play(&mut g, &c.def, &[], Pick::choose(z));
            assert_eq!(g.counter_count(w, CounterType::Growth), 1);
        }
        21450 => assert_eq!(count(&g, x, false), 2),
        21451 => assert_eq!(
            UnifiedObjectSnapshot::from_object_id(&g, x)
                .unwrap()
                .mana_value(),
            1
        ),
        21452 => {
            let st = g.object(x).unwrap().stable_id;
            g.add_counters(x, P, 2).unwrap();
            let aura = play(&mut g, &d("Indestructibility"), &[x], Pick::default());
            assert_eq!(
                g.object(aura).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
            let aura_key = g.object(aura).unwrap().stable_id;
            let second = add(&mut g, "Seal of Fire", A);
            let q = step(&mut g, Step::Upkeep);
            stack(&mut g, q, x, 1, None);
            resolve(&mut g, Pick::choose(second));
            let new = g.find_object_by_stable_id(st).unwrap();
            assert_ne!(x, new);
            same(&g, new, "Seal of Fire");
            assert_eq!(g.counter_count(new, P), 0);
            apply_state_based_actions_with(&mut g, &mut First).unwrap();
            assert!(
                g.players[0]
                    .graveyard
                    .contains(&g.find_object_by_stable_id(aura_key).unwrap())
            );
        }
        _ => {}
    }
}
fn unstable(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, BF);
    let n = match c.id {
        71606 => "Adaptive Automaton",
        71607 => "Maro",
        71608 => "Deadly Insect",
        71609 => "Lone Missionary",
        71610 => "Unstable Shapeshifter",
        _ => "Runeclaw Bear",
    };
    if c.id == 71607 {
        // The original Maro must survive until the copy resolves.
        g.create_object_from_definition(&c.def, A, Zone::Hand);
    }
    let y = play(&mut g, &d(n), &[], Pick::default());
    let q = pending(&mut g);
    stack(&mut g, q, x, 1, None);
    assert!(g.stack.last().unwrap().targets.is_empty());
    if c.id == 71611 {
        play(&mut g, &d("Dress Down"), &[], Pick::default());
    }
    pop(&mut g);
    same(&g, x, n);
    match c.id {
        71606 => {
            assert!(g.chosen_creature_type(y).is_some());
            assert!(g.chosen_creature_type(x).is_none());
        }
        71607 => {
            for i in 1..=3 {
                assert_eq!(g.current_power(y), Some(i), "original Maro");
                assert_eq!(g.current_power(x), Some(i), "copied Maro");
                g.create_object_from_definition(&c.def, A, Zone::Hand);
            }
        }
        71609 => assert!(!pending(&mut g).entries.iter().any(|e| e.source == x)),
        71610 => {
            assert_eq!(count(&g, x, false), 2);
            play(&mut g, &d("Runeclaw Bear"), &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, x, 2, None);
            pop(&mut g);
            pop(&mut g);
            same(&g, x, "Runeclaw Bear");
            assert_eq!(count(&g, x, false), 1);
        }
        71611 => assert_eq!(count(&g, x, false), 0),
        _ => {}
    }
}
fn repeat(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, BF);
    let n = match c.id {
        10477 => "Deadly Insect",
        66867 => "Lone Missionary",
        _ => "Runeclaw Bear",
    };
    let y = add(&mut g, n, A);
    if c.id == 66865 {
        g.add_counters(x, P, 1).unwrap();
        g.add_counters(y, P, 2).unwrap();
        boost(&mut g, y);
    }
    let mut donor = y;
    for i in 0..=1 {
        let expected = g.current_name(donor).unwrap();
        match c.scenario.as_str() {
            "cryptoplasm" => {
                upkeep(&mut g, x, donor);
                if c.id == 14393 {
                    let mut test = g.clone();
                    resolve(
                        &mut test,
                        Pick {
                            decline: true,
                            ..Default::default()
                        },
                    );
                    same(&test, x, &c.name);
                }
            }
            "the" => {
                fund(&mut g, "1");
                pay(&mut g, x, Pick::choose(donor));
                assert!(!g.battlefield.contains(&donor));
            }
            "cemetery" => {
                fund(&mut g, "1");
                g.move_object_by_effect(donor, Zone::Graveyard).unwrap();
                let q = pending(&mut g);
                stack(&mut g, q, x, 1, None);
                assert!(g.stack.last().unwrap().targets.is_empty());
            }
            _ => unreachable!(),
        }
        pop(&mut g);
        same(&g, x, &expected);
        if i == 0 {
            if c.id == 66865 {
                assert_eq!(g.counter_count(x, P), 1);
                assert_eq!(g.current_power(x), Some(3));
            }
            if c.id == 66867 {
                assert!(!pending(&mut g).entries.iter().any(|e| e.source == x));
            }
            if matches!(c.id, 14390 | 66864) {
                let z = clone_of(&mut g, x);
                assert_eq!(count(&g, z, c.id == 66864), 1);
            }
            execute_cleanup_step(&mut g);
            same(&g, x, &expected);
            if !matches!(c.id, 14392 | 10480 | 66866) {
                break;
            }
            g.next_turn();
            g.next_turn();
            donor = add(&mut g, "Serra Angel", A);
        }
    }
}
fn nascent(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, BF);
    let n = if c.id == 44567 {
        "Thalia, Guardian of Thraben"
    } else {
        "Runeclaw Bear"
    };
    let def = if c.id == 44567 {
        subject(&json!({"route":"thalia-guardian-of-thraben","faces":[n]})).remove(0)
    } else {
        d(n)
    };
    let other = g.create_object_from_definition(&def, A, BF);
    let island = d("Island");
    let bottom = g.create_object_from_definition(&island, B, Zone::Library);
    let revealed = g.create_object_from_definition(
        if c.id == 44571 { &island } else { &def },
        B,
        Zone::Library,
    );
    g.create_object_from_definition(&island, B, Zone::Library);
    if c.id == 44569 {
        boost(&mut g, x);
    }
    atk(&mut g, x, Target::Player(B));
    pop(&mut g);
    assert_eq!(g.players[1].library.len(), 3);
    assert!(g.players[1].library.contains(&revealed));
    if c.id == 44571 {
        same(&g, x, &c.name);
        return;
    }
    same(&g, x, n);
    assert_eq!(g.players[1].library.last(), Some(&bottom));
    match c.id {
        44567 => legend(&mut g, x, other),
        44569 => assert_eq!(g.current_power(x), Some(5)),
        44570 => {
            let z = clone_of(&mut g, x);
            execute_cleanup_step(&mut g);
            same(&g, x, &c.name);
            same(&g, z, n);
        }
        _ => {}
    }
}
fn spells(c: &Case) {
    let mut g = game();
    let x = add(&mut g, "Llanowar Elves", A);
    let z = add(&mut g, "Serra Angel", B);
    let n = if c.id == 42706 {
        "Mutavault"
    } else if c.id == 24354 {
        "Lone Missionary"
    } else {
        "Runeclaw Bear"
    };
    let mut v = add(&mut g, n, A);
    if c.id == 42706 {
        fund(&mut g, "1");
        pay(&mut g, v, Pick::default());
        pop(&mut g);
        assert!(g.current_is_creature(v));
    }
    if matches!(c.id, 42704 | 24351) {
        v = clone_of(&mut g, v);
    }
    if c.id == 42702 {
        g.tap(v);
        g.add_counters(v, P, 2).unwrap();
        boost(&mut g, v);
    }
    if matches!(c.id, 42705 | 24348) {
        boost(&mut g, x);
    }
    if c.scenario == "mirrorweave" {
        play(&mut g, &c.def, &[v], Pick::default());
        same(&g, z, n);
    } else {
        if c.id != 24349 {
            g.tap(x);
        }
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            &g,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(id),
            None,
        );
        let mut e = StackEntry::new(id, A).with_targets(vec![Target::Object(x), Target::Object(v)]);
        e.target_assignments =
            ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
        g.push_to_stack(e);
        if c.id == 24352 {
            g.move_object_by_effect(v, Zone::Exile).unwrap();
        }
        pop(&mut g);
        assert!(!g.is_tapped(x) && g.object_has_ability(x, &StaticAbility::hexproof()));
        if c.id == 24352 {
            same(&g, x, "Llanowar Elves");
            return;
        }
        if c.id == 24354 {
            assert!(!pending(&mut g).entries.iter().any(|e| e.source == x));
        }
    }
    same(&g, x, n);
    match c.id {
        42701 => {
            let y = add(&mut g, "Ornithopter", A);
            play(&mut g, &c.def, &[y], Pick::default());
            same(&g, x, "Ornithopter");
        }
        42702 => {
            assert_eq!(g.current_power(x), Some(2));
            assert_eq!(g.counter_count(x, P), 0);
            assert!(!g.is_tapped(x));
        }
        42705 | 24348 => assert_eq!(g.current_power(x), Some(5)),
        42706 => assert!(!g.current_is_creature(x) && !g.current_is_creature(z)),
        _ => {}
    }
    execute_cleanup_step(&mut g);
    same(&g, x, "Llanowar Elves");
    same(&g, z, "Serra Angel");
}
fn mass(c: &Case) {
    for kill in if c.id == 48498 {
        vec![true, false]
    } else {
        vec![false]
    } {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, BF);
        let d = CardDefinitionBuilder::new(CardId::new(), "Victim")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(
                if c.id == 48498 && !kill { 4 } else { 1 },
                if kill { 1 } else { 9 },
            ))
            .build();
        let y = g.create_object_from_definition(&d, B, BF);
        if c.id == 48499 {
            g.mark_damage(y, 2);
        }
        if c.id == 48500 {
            boost(&mut g, y);
        }
        if c.id == 48502 {
            g.add_counters(x, P, 1).unwrap();
            boost(&mut g, x);
        }
        let mut t = CombatState::default();
        t.attackers.push(ironsmith::AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
        t.blockers.insert(x, vec![y]);
        g.combat = Some(t.clone());
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::CombatDamage);
        let events = ironsmith::execute_combat_damage_step(&mut g, &t, false);
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::queue_combat_damage_triggers(&mut g, &events, &mut q);
        apply_state_based_actions_with(&mut g, &mut First).unwrap();
        stack(&mut g, q, x, 1, None);
        if c.id == 48501 {
            let z = add(&mut g, "Runeclaw Bear", A);
            super::prepare::copy_as(&mut g, x, z);
        }
        pop(&mut g);
        if kill {
            assert!(!g.battlefield.contains(&y));
            continue;
        }
        if c.id == 48498 {
            assert!(!g.battlefield.contains(&x));
        }
        same(
            &g,
            y,
            if c.id == 48501 {
                "Runeclaw Bear"
            } else {
                &c.name
            },
        );
        if c.id == 48499 {
            assert_eq!(g.damage_on(y), 3);
            apply_state_based_actions_with(&mut g, &mut First).unwrap();
            assert!(!g.battlefield.contains(&y));
        }
        if c.id == 48500 {
            assert_eq!(
                (g.current_power(y), g.current_toughness(y)),
                (Some(4), Some(6))
            );
        }
        if c.id == 48502 {
            assert_eq!(g.current_power(y), Some(1));
            assert_eq!(g.counter_count(y, P), 0);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "mirror" => mirror(c),
        "identity" => thief(c),
        "essence" => essence(c),
        "estrid's" => invocation(c),
        "unstable" => unstable(c),
        "cryptoplasm" | "the" | "cemetery" => repeat(c),
        "nascent" => nascent(c),
        "mirrorweave" | "fleeting" => spells(c),
        "permeating" => mass(c),
        _ => unreachable!(),
    }
}
