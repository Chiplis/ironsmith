//! New object identity matters even if both source and destination are exile.
//! Distinguish a card leaving a graveyard from the historical event of descent.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, ManaCost, StackEntry, Step, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::PartitionContext,
    events::SpellCastEvent,
    game_loop::{
        check_and_apply_sbas, generate_and_queue_step_triggers, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    triggers::TriggerEvent,
};
const C: PlayerId = PlayerId(2);
fn actual(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn card(t: CardType, mv: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![t])
        .mana_cost(ManaCost::new().add_generic(mv))
        .power_toughness(PowerToughness::fixed(3, 6))
        .build()
}
fn seed(g: &mut GameState, p: PlayerId, z: Zone, t: CardType, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&card(t, 1), p, z);
    }
}
fn gather(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn trigger(g: &mut GameState) {
    let q = gather(g);
    assert_eq!(q.entries.len(), 1);
    stack(g, q);
}
fn cast(g: &mut GameState, d: &CardDefinition, targets: Vec<Target>) {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
    resolve(g);
}
fn action(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,
        LegalAction::CastSpell{spell_id,..} if *spell_id==id)
                || matches!(a,LegalAction::ActivateAbility{source,..} if *source==id)
        })
}
fn leyline(g: &mut GameState) {
    g.create_object_from_definition(
        &actual("leyline-of-the-void", "Leyline of the Void"),
        A,
        Zone::Battlefield,
    );
}
fn end(g: &mut GameState) -> TriggerQueue {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn declare(g: &mut GameState, ids: &[ObjectId], target: AttackTarget) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let ds = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: target.clone(),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    g.combat = Some(combat);
    ironsmith::put_triggers_on_stack(g, &mut q).unwrap();
}
fn process(g: &mut GameState, d: &CardDefinition, key: &str, success: bool) {
    let original = g.battlefield.clone();
    let before = original.len();
    let life = g.player(A).unwrap().life;
    let victim = if matches!(key, "bounce1" | "weaken1" | "cost1" | "tap1") {
        Some(creature(g, "Target", 4, 8))
    } else {
        None
    };
    let other = if key == "nullify2" {
        let spell = g.create_object_from_definition(&card(CardType::Instant, 1), B, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, B));
        Some(spell)
    } else {
        None
    };
    if key == "return1" {
        seed(g, A, Zone::Graveyard, CardType::Instant, 1);
    }
    if key == "discard1" {
        for p in [B, C] {
            seed(g, p, Zone::Hand, CardType::Land, 1);
        }
    }
    let old_hand = g.player(A).unwrap().hand.len();
    let source = match key {
        "tap1" | "loot1" | "token1" | "cost1" => {
            let mana = match key {
                "tap1" => "2u",
                "loot1" => "2",
                "token1" => "1g",
                _ => "1r",
            };
            if key == "loot1" {
                seed(g, A, Zone::Library, CardType::Land, 1);
            }
            fund(g, mana);
            let id = g.create_object_from_definition(
                d,
                A,
                if key == "cost1" {
                    Zone::Hand
                } else {
                    Zone::Battlefield
                },
            );
            let offered = action(g, id);
            assert_eq!(offered.is_some(), success, "processor cost availability");
            if !success {
                return;
            }
            let in_exile = g.exile.iter().copied().collect::<Vec<_>>();
            act(g, A, offered.unwrap(), &mut First).unwrap();
            assert_eq!(
                in_exile.iter().filter(|id| !g.exile.contains(id)).count(),
                1,
                "the cost must process exactly one card before priority returns"
            );
            assert!(g.stack.last().is_some());
            resolve(g);
            id
        }
        _ => {
            let spell = g.create_object_from_definition(d, A, Zone::Stack);
            let stable = g.object(spell).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(spell, A));
            if key.starts_with("cast") {
                let ev = TriggerEvent::new(
                    SpellCastEvent::from_completed_cast(spell, A, Zone::Hand, g),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                for entry in ironsmith::check_triggers(g, &ev) {
                    q.add(entry);
                }
                assert_eq!(q.entries.len(), 1);
                stack(g, q);
                resolve(g);
                resolve(g);
            } else {
                resolve(g);
                if key != "entry2" {
                    trigger(g);
                    resolve(g);
                }
            }
            g.find_object_by_stable_id(stable).unwrap()
        }
    };
    match key {
        "cast2" => assert_eq!(g.battlefield.len(), before + 1 + 3 * usize::from(success)),
        "cast1" => assert_eq!(
            g.player(A).unwrap().life,
            life + if success { 5 } else { 0 }
        ),
        "entry2" => assert_eq!(
            g.counter_count(source, CounterType::PlusOnePlusOne),
            if success { 4 } else { 0 }
        ),
        "nullify2" => {
            assert_eq!(
                g.stack.iter().any(|s| s.object_id == other.unwrap()),
                !success
            );
            if !success {
                resolve(g);
            }
        }
        "cost1" => assert_eq!(g.damage_on(victim.unwrap()), 5),
        "token1" => assert_eq!(g.battlefield.len(), before + 2),
        "loot1" => {
            assert!(g.player(A).unwrap().library.is_empty());
            assert_eq!(g.player(A).unwrap().hand.len(), old_hand);
        }
        "tap1" => assert!(g.is_tapped(victim.unwrap())),
        "return1" => assert_eq!(
            g.player(A).unwrap().hand.len(),
            old_hand + usize::from(success)
        ),
        "discard1" => {
            for p in [B, C] {
                assert_eq!(g.player(p).unwrap().hand.is_empty(), success);
            }
        }
        "weaken1" => assert_eq!(
            g.current_toughness(victim.unwrap()),
            Some(if success { 5 } else { 8 })
        ),
        "bounce1" => assert_eq!(g.battlefield.contains(&victim.unwrap()), !success),
        _ => panic!(),
    }
    // A second application must have fresh legal targets, not those from
    // the first. Preserve only the replacement effect and exiled cards.
    let new = g
        .battlefield
        .iter()
        .copied()
        .filter(|x| !original.contains(x))
        .collect::<Vec<_>>();
    for x in new {
        g.move_object_by_effect(x, Zone::Hand).unwrap();
    }
    let _ = gather(g);
}
fn processor(c: &Case, rule: &str, key: &str) {
    let pair = key.ends_with('2');
    // First check the actual two-owner transfer. A one-card shortfall is a
    // separate minimum-payment test, not evidence against split ownership.
    // Exercise that control both with and without Leyline in the replacement
    // cases, without hiding a failure of the successful transfer.
    let scenarios: &[(bool, bool)] = match (pair, rule) {
        (true, "owners") => &[(true, false)],
        (true, "replace") => &[(true, true), (false, true), (false, false)],
        (_, "replace") => &[(false, true), (true, true)],
        _ => &[(false, false), (true, false)],
    };
    for &(enough, replaced) in scenarios {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        g.turn.active_player = A;
        g.turn.priority_player = Some(A);
        g.turn.turn_number = 2;
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        if replaced {
            leyline(&mut g);
        }
        let own = g.create_object_from_definition(&card(CardType::Creature, 2), A, Zone::Exile);
        let mut exiles = vec![];
        let n = if enough {
            if pair || rule == "owners" || rule == "exact" {
                2
            } else {
                1
            }
        } else {
            usize::from(pair)
        };
        for &p in [B, C].iter().take(n) {
            let x = g.create_object_from_definition(&card(CardType::Creature, 2), p, Zone::Exile);
            if rule == "owners" && p == C {
                assert!(g.set_face_down(x));
            }
            exiles.push((x, g.object(x).unwrap().stable_id, p));
        }
        process(&mut g, &c.def, key, enough);
        assert!(g.exile.contains(&own));
        if !enough {
            for (x, _, _) in exiles {
                assert!(g.exile.contains(&x));
            }
            continue;
        }
        if rule == "exact" {
            assert_eq!(
                exiles
                    .iter()
                    .filter(|(old, _, _)| g.exile.contains(old))
                    .count(),
                1
            );
            assert_eq!(
                g.player(B).unwrap().graveyard.len() + g.player(C).unwrap().graveyard.len(),
                1
            );
            continue;
        }
        if key == "discard1" && replaced {
            // Mind Raker exiles the discarded cards as well. Remove those
            // before checking reuse of the original exiled card.
            let extra = g
                .exile
                .iter()
                .copied()
                .filter(|x| {
                    *x != own
                        && !exiles
                            .iter()
                            .any(|(_, s, _)| g.object(*x).unwrap().stable_id == *s)
                })
                .collect::<Vec<_>>();
            for x in extra {
                g.move_object_by_effect(x, Zone::Library).unwrap();
            }
        }
        if !pair && rule == "owners" {
            let moved = exiles
                .iter()
                .filter(|(old, _, _)| !g.exile.contains(old))
                .count();
            assert_eq!(moved, 1);
            // One-card processors may consume either opponent's card.
            // Exercise the two-card instruction separately in one resolution.
            process(&mut g, &c.def, key, true);
        }
        for (old, stable, p) in exiles {
            let fresh = g
                .find_object_by_stable_id(stable)
                .expect("physical card preserved");
            assert_ne!(fresh, old);
            assert_eq!(g.object(fresh).unwrap().owner, p);
            assert!(!g.is_face_down(fresh));
            if replaced {
                assert!(g.exile.contains(&fresh));
                if !pair {
                    process(&mut g, &c.def, key, true);
                    let again = g.find_object_by_stable_id(stable).unwrap();
                    assert_ne!(again, fresh);
                    assert!(g.exile.contains(&again));
                }
            } else {
                assert!(g.player(p).unwrap().graveyard.contains(&fresh));
            }
        }
    }
    if rule == "owners" && !pair {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        g.turn.active_player = A;
        for p in [B, C] {
            seed(&mut g, p, Zone::Exile, CardType::Creature, 1);
        }
        process(
            &mut g,
            &actual("blight-herder", "Blight Herder"),
            "cast2",
            true,
        );
        for p in [B, C] {
            assert_eq!(g.player(p).unwrap().graveyard.len(), 1);
        }
    }
}
fn pay(c: &Case, key: &str, mana: &str) {
    let soul = key == "soul";
    for n in 0..=if soul { 1 } else { 2 } {
        let mut g = game();
        let id = g.create_object_from_definition(
            &c.def,
            A,
            if soul && n == 1 {
                Zone::Graveyard
            } else {
                Zone::Hand
            },
        );
        let stable = g.object(id).unwrap().stable_id;
        seed(&mut g, A, Zone::Graveyard, CardType::Land, 1);
        seed(&mut g, B, Zone::Graveyard, CardType::Creature, 1);
        seed(&mut g, B, Zone::Battlefield, CardType::Creature, 1);
        seed(&mut g, A, Zone::Graveyard, CardType::Creature, n);
        fund(&mut g, mana);
        let offered = if soul {
            ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        } else {
            action(&g, id)
        };
        assert_eq!(offered.is_some(), n > 0);
        if let Some(legal) = offered {
            act(&mut g, A, legal, &mut First).unwrap();
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.exile.len(), 1);
            let exiled = g.object(*g.exile.first().unwrap()).unwrap();
            assert_eq!(exiled.owner, A);
            assert_eq!(exiled.stable_id == stable, soul);
            assert_eq!(
                g.player(A).unwrap().graveyard.len(),
                if soul { n + 1 } else { n }
            );
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
            if !soul {
                assert_eq!(
                    g.stack.last().unwrap().object_id,
                    g.find_object_by_stable_id(stable).unwrap()
                );
            }
        }
    }
}
fn descend(c: &Case) {
    for n in [0usize, 1, 3] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        seed(&mut g, A, Zone::Battlefield, CardType::Creature, 1);
        seed(&mut g, A, Zone::Library, CardType::Land, 1);
        for (t, p) in [(CardType::Instant, A), (CardType::Creature, B)] {
            let x = g.create_object_from_definition(&card(t, 2), p, Zone::Hand);
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
        }
        for z in [Zone::Hand, Zone::Library, Zone::Battlefield]
            .into_iter()
            .take(n)
        {
            let x = g.create_object_from_definition(&card(CardType::Artifact, 1), A, z);
            let dead = g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            g.move_object_by_effect(dead, Zone::Exile).unwrap();
        }
        let _ = gather(&mut g);
        assert_eq!(
            g.turn_store
                .turn_history
                .player_descended_count_this_turn(A),
            n as u32
        );
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        let q = end(&mut g);
        let times = c.name == "The Mycotyrant";
        assert_eq!(
            q.entries.iter().filter(|e| e.source == id).count(),
            usize::from(n > 0 || times)
        );
        if n > 0 || times {
            let prior = g.battlefield.len();
            stack(&mut g, q);
            resolve(&mut g);
            match c.name.as_str() {
                "The Mycotyrant" => assert_eq!(g.battlefield.len(), prior + n),
                "Enterprising Scallywag" | "Broodrage Mycoid" => {
                    assert_eq!(g.battlefield.len(), prior + 1)
                }
                "Child of the Volcano" | "Deep Goblin Skulltaker" | "Stalactite Stalker" => {
                    assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 1)
                }
                "Corpses of the Lost" => assert_eq!(g.player(A).unwrap().hand.len(), 1),
                _ => assert!(g.stack.is_empty()),
            }
        }
    }
}
fn values(c: &Case) {
    for enough in [false, true] {
        let mut g = game();
        let mut magic = None;
        for mv in [0, 1, 2, 3, 3, if enough { 4 } else { 2 }] {
            magic = Some(g.create_object_from_definition(
                &card(CardType::Creature, mv),
                A,
                Zone::Graveyard,
            ));
        }
        let last = magic.unwrap();
        seed(&mut g, A, Zone::Library, CardType::Land, 3);
        match c.name.as_str() {
            "Tainted Indulgence" => {
                cast(&mut g, &c.def, vec![]);
                assert_eq!(g.player(A).unwrap().hand.len(), if enough { 2 } else { 1 });
            }
            "Graveyard Shift" => {
                let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
                fund(&mut g, "4b");
                assert!(action(&g, id).is_some());
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                assert_eq!(action(&g, id).is_some(), enough);
            }
            "Sewer Crocodile" => {
                let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                fund(&mut g, "u");
                assert_eq!(action(&g, id).is_some(), enough);
                fund(&mut g, "3");
                assert!(action(&g, id).is_some());
            }
            "Sanguine Spy" => {
                let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let q = end(&mut g);
                assert_eq!(
                    q.entries.iter().filter(|e| e.source == id).count(),
                    usize::from(enough)
                );
                if enough {
                    stack(&mut g, q);
                    for remove in [false, true] {
                        let mut state = g.clone();
                        if remove {
                            state.move_object_by_effect(last, Zone::Exile).unwrap();
                        }
                        resolve(&mut state);
                        let p = state.player(A).unwrap();
                        assert_eq!(
                            (p.life, p.hand.len()),
                            if remove { (20, 0) } else { (18, 1) }
                        );
                    }
                }
            }
            _ => {
                let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let power = g.current_power(id).unwrap();
                let toughness = g.current_toughness(id).unwrap();
                g.move_object_by_effect(last, Zone::Exile).unwrap();
                let boost = if !enough {
                    0
                } else if c.name == "Snooping Newsie" {
                    1
                } else {
                    2
                };
                assert_eq!(g.current_power(id), Some(power - boost));
                assert_eq!(g.current_toughness(id), Some(toughness - boost));
                if c.id == 4532 && enough {
                    let mut state = game();
                    let id = state.create_object_from_definition(&c.def, A, Zone::Battlefield);
                    for mv in 0..5 {
                        state.create_object_from_definition(
                            &card(CardType::Creature, mv),
                            A,
                            Zone::Graveyard,
                        );
                    }
                    let last = *state.player(A).unwrap().graveyard.last().unwrap();
                    state.mark_damage(id, 2);
                    let _ = gather(&mut state);
                    assert!(state.battlefield.contains(&id));
                    state.move_object_by_effect(last, Zone::Exile).unwrap();
                    let _ = gather(&mut state);
                    assert!(!state.battlefield.contains(&id));
                }
            }
        }
    }
}
fn god(c: &Case, key: &str) {
    for n in [0usize, 1, 2, 5] {
        let mut g = game();
        let owner = if key == "stolen" { B } else { A };
        let id = g.create_object_from_definition(&c.def, owner, Zone::Battlefield);
        if key == "stolen" {
            g.set_current_controller(id, A).unwrap();
            assert_eq!(g.current_controller(id), Some(A));
        }
        let stable = g.object(id).unwrap().stable_id;
        seed(&mut g, owner, Zone::Library, CardType::Land, n);
        let immediate = key == "blink" && n % 2 == 0;
        if key == "blink" {
            let d = if immediate {
                actual("cloudshift", "Cloudshift")
            } else {
                actual("long-road-home", "Long Road Home")
            };
            cast(&mut g, &d, vec![Target::Object(id)]);
        } else if n % 2 == 0 || key == "stolen" {
            g.mark_damage(id, 100);
        } else {
            g.move_object_by_effect(id, Zone::Exile).unwrap();
        }
        let mut q = gather(&mut g);
        q.entries.retain(|e| e.source == id);
        assert_eq!(q.entries.len(), 1);
        assert_eq!(q.entries[0].controller, A);
        stack(&mut g, q);
        let current = g.find_object_by_stable_id(stable).unwrap();
        let other = if key == "other" {
            let zone = if n % 2 == 0 {
                Zone::Exile
            } else {
                Zone::Graveyard
            };
            Some(g.move_object_by_effect(current, zone).unwrap())
        } else {
            None
        };
        resolve(&mut g);
        if let Some(new) = other {
            assert_eq!(g.find_object_by_stable_id(stable), Some(new));
            assert_eq!(g.player(owner).unwrap().library.len(), n);
        } else if immediate {
            assert!(g.battlefield.contains(&current));
            assert_eq!(g.player(A).unwrap().library.len(), n);
        } else {
            let x = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(
                g.player(owner).unwrap().library.iter().rev().nth(n.min(2)),
                Some(&x)
            );
            if key == "blink" {
                let q = end(&mut g);
                stack(&mut g, q);
                for _ in 0..3 {
                    if g.stack.is_empty() {
                        break;
                    }
                    resolve(&mut g);
                }
                assert!(g.player(A).unwrap().library.contains(&x));
            }
        }
    }
}
struct Surveil(usize);
impl DecisionMaker for Surveil {
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        assert_eq!(c.cards.len(), 2);
        c.cards.iter().take(self.0).map(|x| x.0).collect()
    }
}
fn surveil(c: &Case) {
    for n in 0..=2 {
        let mut g = game();
        seed(&mut g, A, Zone::Graveyard, CardType::Land, 7);
        seed(&mut g, A, Zone::Library, CardType::Land, 3);
        let kept = g
            .player(A)
            .unwrap()
            .library
            .iter()
            .rev()
            .skip(n)
            .take(2 - n)
            .map(|x| g.object(*x).unwrap().stable_id)
            .collect::<Vec<_>>();
        cast(&mut g, &c.def, vec![]);
        trigger(&mut g);
        resolve_stack_entry_with(&mut g, &mut Surveil(n))
            .unwrap()
            .expect_complete();
        let q = gather(&mut g);
        let p = g.player(A).unwrap();
        assert_eq!(p.hand.len(), 2 - n);
        assert_eq!(p.life, 20 - 3 * (2 - n) as i32);
        assert_eq!(p.graveyard.len(), 7 + n);
        for stable in kept {
            assert!(
                p.hand
                    .contains(&g.find_object_by_stable_id(stable).unwrap())
            );
        }
        assert_eq!(q.entries.len(), usize::from(n == 1));
        if n == 1 {
            stack(&mut g, q);
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, 19);
        }
    }
}
fn ancient(c: &Case, key: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    if key == "reflexive" {
        for p in [A, B] {
            seed(&mut g, p, Zone::Library, CardType::Land, 5);
        }
        g.create_object_from_definition(&card(CardType::Creature, 3), A, Zone::Library);
        fund(&mut g, "2ub");
        let legal = action(&g, id).unwrap();
        act(&mut g, A, legal, &mut First).unwrap();
        assert!(g.stack.last().unwrap().targets.is_empty());
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        trigger(&mut g);
        let Target::Player(p) = g.stack.last().unwrap().targets[0] else {
            panic!()
        };
        resolve(&mut g);
        assert_eq!(g.player(p).unwrap().library.len(), 2);
    } else {
        seed(&mut g, A, Zone::Graveyard, CardType::Artifact, 7);
        seed(&mut g, A, Zone::Graveyard, CardType::Instant, 1);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        // The negative control uses the same initialized combat and
        // continuous restrictions as the positive declaration.
        let mut below = g.clone();
        below.mark_combat_phase_started();
        below.refresh_continuous_state().unwrap();
        let x = g.create_object_from_definition(&card(CardType::Land, 0), A, Zone::Graveyard);
        declare(&mut g, &[id], AttackTarget::Player(B));
        g.move_object_by_effect(x, Zone::Exile).unwrap();
        let _ = gather(&mut g);
        let combat = g.combat.as_ref().unwrap().clone();
        assert_eq!(combat.attackers[0].creature, id);
        ironsmith::execute_combat_damage_step(&mut g, &combat, false);
        assert_eq!(g.player(B).unwrap().life, 12);
        assert!(
            !super::myriad::attacks(&below, &[(id, B)]),
            "a new declaration requires eight permanent cards"
        );
    }
}
fn slide(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let watch = CardDefinitionBuilder::new(CardId::new(), "Watcher")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            ironsmith::triggers::Trigger::turned_face_up(ironsmith::ObjectFilter::creature()),
            vec![Effect::gain_life(1)],
        )
        .build();
    let witness = g.create_object_from_definition(&watch, A, Zone::Battlefield);
    let target = creature(&mut g, "Hidden", 5, 5);
    let stable = g.object(target).unwrap().stable_id;
    assert!(g.set_face_down(target));
    let trigger = g
        .object(src)
        .unwrap()
        .abilities
        .iter()
        .find_map(|a| {
            if let AbilityKind::Triggered(t) = &a.kind {
                Some(t.effects.clone())
            } else {
                None
            }
        })
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(src, A, trigger).with_targets(vec![Target::Object(target)]),
    );
    resolve(&mut g);
    let exiled = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.exile.contains(&exiled) && !g.is_face_down(exiled));
    let q = end(&mut g);
    stack(&mut g, q);
    resolve(&mut g);
    let returned = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&returned) && !g.is_face_down(returned));
    assert_eq!(g.current_power(returned), Some(5));
    assert!(!gather(&mut g).entries.iter().any(|e| e.source == witness));
}
fn courier(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    seed(&mut g, A, Zone::Library, CardType::Creature, 1);
    declare(&mut g, &[id], AttackTarget::Player(B));
    resolve(&mut g);
    let hidden = *g.exile.first().unwrap();
    assert!(g.is_face_down(hidden));
    let hand = g.move_object_by_effect(id, Zone::Hand).unwrap();
    let new = g.move_object_by_effect(hand, Zone::Battlefield).unwrap();
    assert_ne!(new, id);
    fund(&mut g, "r");
    let action = action(&g, new).unwrap();
    act(&mut g, A, action, &mut First).unwrap();
    resolve(&mut g);
    assert!(g.exile.contains(&hidden) && g.is_face_down(hidden));
    assert!(g.player(A).unwrap().hand.is_empty());
}
fn origins(c: &Case, key: &str) {
    for replace in [false, true] {
        let mut g = game();
        if replace {
            if key == "living" {
                leyline(&mut g);
            } else {
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            }
        }
        let v = g.create_object_from_definition(&card(CardType::Creature, 2), B, Zone::Battlefield);
        let stable = g.object(v).unwrap().stable_id;
        if key == "living" {
            let prior =
                g.create_object_from_definition(&card(CardType::Creature, 4), B, Zone::Graveyard);
            let old = g.object(prior).unwrap().stable_id;
            cast(&mut g, &c.def, vec![]);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(old).unwrap())
            );
        } else {
            let id = g.create_object_from_definition(
                &actual("blood-artist", "Blood Artist"),
                A,
                Zone::Battlefield,
            );
            g.mark_damage(v, 10);
            let q = gather(&mut g);
            assert_eq!(
                q.entries.iter().filter(|e| e.source == id).count(),
                usize::from(!replace)
            );
        }
        let x = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            g.object(x).unwrap().zone,
            if replace {
                Zone::Exile
            } else {
                Zone::Graveyard
            }
        );
    }
}
fn exact_name(c: &Case) {
    let mut g = game();
    let ty = match c.name.as_str() {
        "Scour" => CardType::Enchantment,
        "Splinter" => CardType::Artifact,
        "Sowing Salt" => CardType::Land,
        "Eradicate" => CardType::Creature,
        _ => panic!(),
    };
    let d = card(ty, 1);
    let victim = g.create_object_from_definition(&d, B, Zone::Battlefield);
    let spare = g.create_object_from_definition(&d, B, Zone::Battlefield);
    for z in [Zone::Hand, Zone::Graveyard, Zone::Library] {
        g.create_object_from_definition(&d, B, z);
    }
    cast(&mut g, &c.def, vec![Target::Object(victim)]);
    assert!(g.battlefield.contains(&spare) && !g.battlefield.contains(&victim));
    assert_eq!(g.exile.len(), 4);
}
fn destination(c: &Case, key: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let stable = g.object(id).unwrap().stable_id;
    seed(&mut g, A, Zone::Library, CardType::Land, 10);
    seed(&mut g, B, Zone::Library, CardType::Land, 10);
    let mut entry = StackEntry::new(id, A);
    match c.name.as_str() {
        "Reminisce"
        | "Beacon of Immortality"
        | "Beacon of Tomorrows"
        | "Beacon of Destruction"
        | "Blue Sun's Zenith"
        | "Red Sun's Zenith" => entry.targets.push(Target::Player(A)),
        _ => {}
    }
    if c.name.contains("Zenith") {
        entry.x_value = Some(1);
    }
    g.push_to_stack(entry);
    if key == "counter" {
        let enemy =
            g.create_object_from_definition(&card(CardType::Artifact, 1), B, Zone::Battlefield);
        g.push_to_stack(StackEntry::ability(
            enemy,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(id))],
        ));
    } else {
        seed(&mut g, A, Zone::Graveyard, CardType::Creature, 2);
    }
    resolve(&mut g);
    let new = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(
        g.player(A)
            .unwrap()
            .graveyard
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        vec![new]
    );
    if key == "counter" {
        assert_eq!(g.player(A).unwrap().library.len(), 10);
        assert_eq!(g.player(A).unwrap().life, 20);
        assert_eq!(g.battlefield.len(), 1);
    }
}
fn implement(c: &Case) {
    for z in [Zone::Hand, Zone::Graveyard] {
        let mut g = game();
        seed(&mut g, A, Zone::Library, CardType::Land, 1);
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.move_object_by_effect(x, z).unwrap();
        let q = gather(&mut g);
        assert_eq!(q.entries.len(), usize::from(z == Zone::Graveyard));
        if z == Zone::Graveyard {
            stack(&mut g, q);
            resolve(&mut g);
            assert!(g.player(A).unwrap().library.is_empty());
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
    }
}
fn squirm(c: &Case) {
    for remove in [false, true] {
        let mut g = game();
        let target =
            g.create_object_from_definition(&card(CardType::Creature, 2), A, Zone::Graveyard);
        let stable = g.object(target).unwrap().stable_id;
        let other = g.create_object_from_definition(&card(CardType::Land, 0), A, Zone::Graveyard);
        seed(&mut g, A, Zone::Graveyard, CardType::Instant, 2);
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(target)]));
        if remove {
            g.move_object_by_effect(other, Zone::Hand).unwrap();
        }
        resolve(&mut g);
        let now = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            g.object(now).unwrap().zone,
            if remove {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            }
        );
    }
}
pub(super) fn run(c: &Case) {
    let parts: Vec<_> = c.scenario.split(':').collect();
    match parts.as_slice() {
        [rule @ ("owners" | "replace" | "exact"), key] => processor(c, rule, key),
        [key @ ("skaab" | "soul"), mana] => pay(c, key, mana),
        ["god", key] => god(c, key),
        ["descend"] => descend(c),
        ["squirm"] => squirm(c),
        ["values"] => values(c),
        ["surveil"] => surveil(c),
        [key @ ("attack" | "reflexive")] => ancient(c, key),
        ["slide"] => slide(c),
        ["courier"] => courier(c),
        ["same-name"] => exact_name(c),
        ["implement"] => implement(c),
        [key @ ("leyline" | "living")] => origins(c, key),
        [key @ ("counter" | "shuffle")] => destination(c, key),
        _ => panic!(),
    }
}
