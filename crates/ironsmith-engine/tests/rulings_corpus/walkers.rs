//! Loyalty actions, animation and combat with a permanent that has two roles.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, Effect, LegalAction,
    ObjectFilter, StackEntry, Step, Subtype, Target, TriggerQueue, Until,
    combat_state::{declare_attackers, declare_blockers},
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
};
const L: CounterType = CounterType::Loyalty;
const P: CounterType = CounterType::PlusOnePlusOne;
fn named(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn permanent(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    let effect = ironsmith::effects::MoveToZoneEffect::new(
        ChooseSpec::SpecificObject(id),
        Zone::Battlefield,
        false,
    );
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, p, vec![Effect::new(effect)]));
    resolve(g);
    let x = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn jura(g: &mut GameState, p: PlayerId) -> ObjectId {
    permanent(g, &named("Gideon Jura", "gideon-jura"), p)
}
fn subject_walker(g: &mut GameState, c: &Case) -> ObjectId {
    let d = if c.name.starts_with("Kytheon") {
        c.faces
            .iter()
            .find(|d| d.card.name == "Gideon, Battle-Forged")
            .unwrap()
    } else {
        &c.def
    };
    let id = permanent(g, d, A);
    assert!(g.counter_count(id, L) > 0);
    id
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn trigger_count(g: &mut GameState, src: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.iter().filter(|e| e.source == src).count()
}
fn activate(g: &mut GameState, id: ObjectId, n: usize) {
    g.turn.priority_player = Some(A);
    let index = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
        .nth(n)
        .unwrap()
        .0;
    let action = LegalAction::ActivateAbility {
        source: id,
        ability_index: index,
    };
    assert!(
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .contains(&action),
        "unavailable {action:?}"
    );
    act(g, A, action, &mut First).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, id);
}
fn animate(g: &mut GameState, id: ObjectId, name: &str) {
    let n = match name {
        "Gideon Jura" | "Kytheon, Hero of Akros // Gideon, Battle-Forged" => 2,
        "Gideon, Ally of Zendikar" | "Gideon, the Oathsworn" => 0,
        "Gideon Blackblade" => {
            assert!(g.current_is_creature(id));
            return;
        }
        _ => 1,
    };
    assert!(!g.current_is_creature(id));
    activate(g, id, n);
    resolve(g);
    assert!(g.current_is_creature(id));
}
fn walker(g: &GameState, id: ObjectId) -> bool {
    g.current_card_types(id)
        .unwrap()
        .contains(&CardType::Planeswalker)
}
fn hit(g: &mut GameState, id: ObjectId, amount: i32) {
    let src = creature(g, "Shooter", 1, 1);
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::deal_damage(amount, ChooseSpec::SpecificObject(id))],
    ));
    resolve(g)
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
}
fn can(g: &GameState, id: ObjectId) -> bool {
    ironsmith::can_attack(g.object(id).unwrap(), g)
}
fn pt(g: &GameState, id: ObjectId, n: i32) {
    assert_eq!(
        (g.current_power(id), g.current_toughness(id)),
        (Some(n), Some(n))
    );
}
fn animation(c: &Case, k: &str) {
    let mut g = game();
    let x = subject_walker(&mut g, c);
    let watch = CardDefinitionBuilder::new(CardId::new(), "Entry watcher")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            ironsmith::triggers::Trigger::enters_battlefield(ObjectFilter::creature(), None),
            vec![Effect::gain_life(1)],
        )
        .build();
    let witness = g.create_object_from_definition(&watch, A, Zone::Battlefield);
    let stable = g.object(x).unwrap().stable_id;
    animate(&mut g, x, &c.name);
    assert!(walker(&g, x));
    match k {
        "entry" => {
            assert_eq!(g.find_object_by_stable_id(stable), Some(x));
            assert_eq!(trigger_count(&mut g, witness), 0);
            let d = CardDefinitionBuilder::new(CardId::new(), "New arrival")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            permanent(&mut g, &d, A);
            assert_eq!(trigger_count(&mut g, witness), 1);
        }
        "strip" | "types" => {
            if k == "strip" {
                let src = g.new_object_id();
                g.effect_store.continuous_effects.add_effect(
                    ContinuousEffect::new(
                        src,
                        A,
                        EffectTarget::Specific(x),
                        Modification::RemoveAllAbilities,
                    )
                    .until(Until::EndOfTurn),
                );
                g.refresh_continuous_state().unwrap();
                assert!(g.current_abilities(x).unwrap().is_empty());
            }
            assert!(walker(&g, x) && g.current_is_creature(x));
            let types = g.current_subtypes(x).unwrap();
            assert!(types.contains(&Subtype::Gideon) && types.contains(&Subtype::Soldier));
            assert_eq!(
                types.contains(&Subtype::Human),
                c.name != "Gideon, the Oathsworn"
            );
            assert_eq!(
                types.contains(&Subtype::Ally),
                c.name == "Gideon, Ally of Zendikar"
            );
        }
        "sick" => {
            assert!(!can(&g, x));
            g.remove_summoning_sickness(x);
            assert!(can(&g, x));
        }
        "damage" => {
            let loyalty = g.counter_count(x, L);
            hit(&mut g, x, 1);
            assert_eq!((g.damage_on(x), g.counter_count(x, L)), (0, loyalty));
            let spell = g.create_object_from_definition(
                &named("Unstable Footing", "unstable-footing"),
                A,
                Zone::Stack,
            );
            g.push_to_stack(StackEntry::new(spell, A));
            resolve(&mut g);
            assert!(!g.can_prevent_damage_of_kind(false));
            hit(&mut g, x, 1);
            assert_eq!((g.damage_on(x), g.counter_count(x, L)), (1, loyalty - 1));
            hit(&mut g, x, (loyalty - 1) as i32);
            assert_eq!(g.counter_count(x, L), 0);
            sba(&mut g);
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(stable).unwrap())
            );
        }
        "fixed" => {
            let n = g.counter_count(x, L) as i32;
            pt(&g, x, n);
            g.add_counters(x, L, 3);
            pt(&g, x, n);
        }
        "block" => {
            g.set_current_controller(x, B).unwrap();
            let a = creature(&mut g, "Blocked", 1, 10);
            let b = creature(&mut g, "Unblocked", 1, 10);
            for id in [a, b] {
                g.remove_summoning_sickness(id);
            }
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut combat = CombatState::default();
            declare_attackers(
                &mut g,
                &mut combat,
                vec![
                    (a, AttackTarget::Planeswalker(x)),
                    (b, AttackTarget::Planeswalker(x)),
                ],
            )
            .unwrap();
            g.turn.step = Some(Step::DeclareBlockers);
            declare_blockers(&mut g, &mut combat, vec![(x, a)]).unwrap();
            g.combat = Some(combat.clone());
            ironsmith::execute_combat_damage_step(&mut g, &combat, false);
            assert_eq!(g.damage_on(a), g.current_power(x).unwrap() as u32);
            assert_eq!(g.damage_on(b), 0);
        }
        _ => unreachable!(),
    }
}
fn enemy(g: &mut GameState) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Attacker")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    g.create_object_from_definition(&d, B, Zone::Battlefield)
}
fn forced(c: &Case, k: &str) {
    let mut g = game();
    let x = subject_walker(&mut g, c);
    let mut a = enemy(&mut g);
    activate(&mut g, x, 0);
    resolve(&mut g);
    if k == "late" {
        g.move_object_by_effect(a, Zone::Exile).unwrap();
        a = enemy(&mut g);
    }
    g.next_turn();
    assert_eq!(g.turn.active_player, B);
    g.remove_summoning_sickness(a);
    let ok = |g: &GameState, t: Option<AttackTarget>| {
        declare_attackers(
            &mut g.clone(),
            &mut CombatState::default(),
            t.into_iter().map(|target| (a, target)).collect(),
        )
        .is_ok()
    };
    for _ in 0..if k == "combats" { 2 } else { 1 } {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.mark_combat_phase_started();
        g.refresh_continuous_state().unwrap();
        assert!(ok(&g, Some(AttackTarget::Planeswalker(x))));
        assert!(!ok(&g, None));
        assert!(!ok(&g, Some(AttackTarget::Player(A))));
    }
    if k == "unable" {
        g.tap(a);
        assert!(ok(&g, None));
        assert!(!ok(&g, Some(AttackTarget::Planeswalker(x))));
    }
    if k == "absent" {
        g.move_object_by_effect(x, Zone::Exile).unwrap();
        assert!(ok(&g, None));
        assert!(ok(&g, Some(AttackTarget::Player(A))));
    }
}
fn oath(c: &Case) {
    for n in [1usize, 2] {
        let mut g = game();
        let x = subject_walker(&mut g, c);
        animate(&mut g, x, &c.name);
        let a = permanent(&mut g, &named("Gideon's Company", "gideon-s-company"), A);
        let b = creature(&mut g, "Scout", 1, 1);
        let mut combat = CombatState::default();
        let mut q = TriggerQueue::new();
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let ds = [x, a, b]
            .into_iter()
            .take(n + 1)
            .map(|id| {
                g.remove_summoning_sickness(id);
                AttackerDeclaration {
                    creature: id,
                    target: AttackTarget::Player(B),
                }
            })
            .collect::<Vec<_>>();
        ironsmith::game_loop::apply_attacker_declarations_with_dm(
            &mut g,
            &mut combat,
            &mut q,
            &ds,
            &mut First,
        )
        .unwrap();
        g.combat = Some(combat);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), n - 1);
        if n == 2 {
            resolve(&mut g);
        }
        assert_eq!(g.counter_count(x, P), 0);
        for id in [a, b] {
            assert_eq!(g.counter_count(id, P), (n - 1) as u32);
        }
    }
}
fn conversion(c: &Case, k: &str) {
    let mut g = game();
    let x = jura(&mut g, A);
    let n = g.counter_count(x, L);
    assert_eq!(n, 6);
    if c.name == "Spark Rupture" {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.refresh_continuous_state().unwrap();
        assert!(!walker(&g, x) && g.current_is_creature(x));
        pt(&g, x, 6);
        match k {
            "rupture" => {
                hit(&mut g, x, 1);
                assert_eq!(g.counter_count(x, L), 6);
                assert_eq!(g.damage_on(x), 1);
                let a = enemy(&mut g);
                g.next_turn();
                g.remove_summoning_sickness(a);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                assert!(
                    declare_attackers(
                        &mut g.clone(),
                        &mut CombatState::default(),
                        vec![(a, AttackTarget::Player(A))]
                    )
                    .is_ok()
                );
                assert!(
                    declare_attackers(
                        &mut g,
                        &mut CombatState::default(),
                        vec![(a, AttackTarget::Planeswalker(x))]
                    )
                    .is_err()
                );
            }
            "zero" => {
                let stable = g.object(x).unwrap().stable_id;
                g.remove_counters(x, L, n, None, None).unwrap();
                g.refresh_continuous_state().unwrap();
                assert!(walker(&g, x) && !g.current_is_creature(x));
                sba(&mut g);
                assert!(
                    g.player(A)
                        .unwrap()
                        .graveyard
                        .contains(&g.find_object_by_stable_id(stable).unwrap())
                );
            }
            _ => {
                g.add_counters(x, L, 2);
                pt(&g, x, 8);
                g.remove_counters(x, L, 4, None, None).unwrap();
                pt(&g, x, 4);
            }
        }
        return;
    }
    let src = permanent(&mut g, &c.def, A);
    if c.name == "Sarkhan the Masterless" {
        activate(&mut g, src, 0);
        resolve(&mut g);
        assert!(!walker(&g, src));
        pt(&g, src, 4);
        pt(&g, x, 4);
    } else {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::generate_and_queue_step_triggers(&mut g, &mut q);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g);
        pt(&g, x, 3);
    }
    assert!(!walker(&g, x) && g.current_is_creature(x));
    if k == "delay" {
        assert!(!can(&g, x));
        g.remove_summoning_sickness(x);
        assert!(can(&g, x));
    } else {
        hit(&mut g, x, 1);
        assert_eq!(g.counter_count(x, L), n);
        assert_eq!(g.damage_on(x), 1);
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        activate(&mut g, x, 0);
        assert_eq!(g.counter_count(x, L), n + 2);
    }
}
fn other(c: &Case, k: &str) {
    let mut g = game();
    match k {
        "search" => {
            let d = named("Gideon, the Oathsworn", "gideon-the-oathsworn");
            let x = g.create_object_from_definition(&d, A, Zone::Library);
            let stable = g.object(x).unwrap().stable_id;
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "2ww");
            let action = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
                .unwrap();
            act(&mut g, A, action, &mut First).unwrap();
            resolve(&mut g);
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(stable).unwrap())
            );
        }
        "no_activation" => {
            let x = jura(&mut g, A);
            let y = permanent(&mut g, &c.def, A);
            fund(&mut g, "3w");
            activate(&mut g, y, 0);
            resolve(&mut g);
            assert_eq!(g.counter_count(x, L), 7);
            assert!(!g.current_is_creature(x));
            assert!(g.stack.is_empty());
            activate(&mut g, x, 2);
            resolve(&mut g);
            assert!(g.current_is_creature(x));
        }
        "count" | "both" | "dies" => {
            let y = permanent(&mut g, &c.def, A);
            let x = permanent(&mut g, &named("Gideon Blackblade", "gideon-blackblade"), A);
            assert!(walker(&g, x) && g.current_is_creature(x));
            if k == "dies" {
                g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                assert_eq!(trigger_count(&mut g, y), 1);
            } else if k == "both" {
                activate(&mut g, y, 1);
                resolve(&mut g);
                assert_eq!((g.counter_count(x, P), g.counter_count(x, L)), (1, 5));
                assert_eq!(g.counter_count(y, L), 3);
            } else {
                activate(&mut g, y, 0);
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().life, 23);
            }
        }
        "snapshot" | "untap" => {
            for i in 0..if k == "snapshot" { 2 } else { 1 } {
                let mut g = game();
                let x = subject_walker(&mut g, c);
                if i == 1 {
                    g.add_counters(x, L, 6);
                }
                let a = creature(&mut g, "Tapped", 1, 1);
                g.tap(a);
                activate(&mut g, x, 2 * i);
                let b = creature(&mut g, "Untapped", 1, 1);
                resolve(&mut g);
                assert!(!g.is_tapped(a) || i == 1);
                let late = creature(&mut g, "Late", 1, 1);
                pt(&g, late, 1);
                for id in [a, b] {
                    pt(&g, id, 2 + i as i32);
                }
            }
        }
        "ultimate" => {
            let x = subject_walker(&mut g, c);
            let y = enemy(&mut g);
            let stable = g.object(x).unwrap().stable_id;
            g.add_counters(x, L, 5);
            activate(&mut g, x, 1);
            sba(&mut g);
            resolve(&mut g);
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(stable).unwrap())
            );
            assert!(!g.battlefield.contains(&y));
        }
        "source" => {
            let y = creature(&mut g, "Source", 1, 1);
            let x = subject_walker(&mut g, c);
            activate(&mut g, x, 0);
            assert!(g.stack.last().unwrap().targets.contains(&Target::Object(y)));
            resolve(&mut g);
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            g.push_to_stack(StackEntry::ability(
                y,
                A,
                vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B))],
            ));
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        "illegal" | "loyalty" => {
            if k == "illegal" {
                g = GameState::new(vec!["Alice".into(), "Bob".into(), "Cara".into()], 20);
                g.turn.phase = Phase::FirstMain;
                g.turn.step = None;
                g.turn.active_player = A;
                g.turn.priority_player = Some(A);
            }
            let x = subject_walker(&mut g, c);
            enemy(&mut g);
            activate(&mut g, x, 0);
            assert!(g.stack.last().unwrap().targets.contains(&Target::Player(B)));
            assert_eq!(g.counter_count(x, L), 5);
            if k == "illegal" {
                assert!(g.leave_game(B).unwrap());
            } else {
                enemy(&mut g);
            }
            resolve(&mut g);
            assert_eq!(g.counter_count(x, L), if k == "illegal" { 5 } else { 7 });
        }
        "detach" | "counters" => {
            let x = subject_walker(&mut g, c);
            assert!(g.current_is_creature(x));
            let mut gear = vec![];
            if k == "detach" {
                for (name, route) in [("Bonesplitter", "bonesplitter"), ("Pacifism", "pacifism")] {
                    let id =
                        g.create_object_from_definition(&named(name, route), A, Zone::Battlefield);
                    assert!(g.attach_object_to_target(id, AttachmentTarget::Object(x)));
                    gear.push(id);
                }
                sba(&mut g);
                assert!(
                    gear.iter()
                        .all(|&id| g.object(id).unwrap().attached_to.is_some())
                );
            } else {
                g.add_counters(x, P, 2);
                pt(&g, x, 6);
            }
            g.next_turn();
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            g.refresh_continuous_state().unwrap();
            sba(&mut g);
            assert!(!g.current_is_creature(x));
            if k == "detach" {
                assert!(g.object(gear[0]).unwrap().attached_to.is_none());
                assert!(!g.battlefield.contains(&gear[1]));
            } else {
                assert_eq!(g.counter_count(x, P), 2);
                g.next_turn();
                g.refresh_continuous_state().unwrap();
                pt(&g, x, 6);
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    let k = c.scenario.as_str();
    match k {
        "entry" | "sick" | "types" | "strip" | "damage" | "fixed" | "block" => animation(c, k),
        "late" | "unable" | "absent" | "combats" => forced(c, k),
        "company" | "attack" => oath(c),
        "rupture" | "zero" | "variable" | "delay" | "dragon" | "bird" => conversion(c, k),
        _ => other(c, k),
    }
}
