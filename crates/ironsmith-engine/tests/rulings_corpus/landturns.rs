//! Exercise untap steps, restrictions tied to a permanent, and decisions during resolution.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    CombatState, DecisionMaker, LegalAction, StackEntry, Step, Subtype, Target, TriggerQueue,
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    object::AttachmentTarget,
    special_actions::{SpecialAction, perform, perform_activate_mana_ability},
};
const BF: Zone = Zone::Battlefield;
fn named(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ',char::from(39)],"-"),"faces":[n]})).remove(0)
}
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
}
fn stage(g: &mut GameState, id: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let (i, p) = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    g.push_to_stack(
        StackEntry::ability(id, A, p)
            .with_ability_index(i)
            .with_targets(targets),
    );
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn test(g: &mut GameState, p: PlayerId, t: CardType) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Control")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(3, 6))
        .build();
    place(g, &d, p, BF)
}
fn attach(g: &mut GameState, x: ObjectId, y: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
    g.refresh_continuous_state().unwrap();
}
fn tick(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    ironsmith::turn::execute_untap_step(g);
}
fn pend(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn at(g: &mut GameState, s: Step) {
    g.turn.phase = match s {
        Step::End => Phase::Ending,
        Step::Upkeep => Phase::Beginning,
        _ => Phase::Combat,
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn declare(g: &mut GameState, a: ObjectId) -> (CombatState, TriggerQueue) {
    g.remove_summoning_sickness(a);
    g.mark_combat_phase_started();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    ironsmith::apply_attacker_declarations(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: a,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    (combat, q)
}
fn blocks(g: &mut GameState, a: ObjectId, bs: &[ObjectId]) -> TriggerQueue {
    let (mut combat, mut q) = declare(g, a);
    g.turn.step = Some(Step::DeclareBlockers);
    let ds = bs
        .iter()
        .map(|&b| BlockerDeclaration {
            blocker: b,
            blocking: a,
        })
        .collect::<Vec<_>>();
    ironsmith::apply_blocker_declarations(g, &mut combat, &mut q, &ds, B).unwrap();
    g.combat = Some(combat);
    q
}
struct Pick(usize);
impl DecisionMaker for Pick {
    fn decide_objects(&mut self, g: &GameState, x: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids = First.decide_objects(g, x);
        if x.min == 0
            && x.candidates
                .iter()
                .any(|o| g.current_has_card_type(o.id, Land))
        {
            ids.truncate(self.0);
        }
        ids
    }
    fn decide_boolean(&mut self, _: &GameState, x: &BooleanContext) -> bool {
        self.0 != 0 && x.can_accept
    }
    fn decide_options(&mut self, g: &GameState, x: &SelectOptionsContext) -> Vec<usize> {
        if self.0 == 0 && x.min == 0 {
            vec![]
        } else {
            First.decide_options(g, x)
        }
    }
}
fn untap(c: &Case) {
    let limit = match c.id {
        25059 => 3,
        28615 | 47858 | 47859 => 7,
        48453 | 69612 | 69613 => 5,
        53769 => 4,
        68635 => 6,
        _ => 2,
    };
    let mut g = game();
    for _ in 0..9 {
        place(&mut g, &named("Forest"), A, Zone::Library);
        place(&mut g, &named("Forest"), B, Zone::Library);
    }
    match c.id {
        25059 | 49688 | 68635 => spell(&mut g, c, vec![]),
        60410 => {
            let x = test(&mut g, B, Creature);
            spell(&mut g, c, vec![Target::Object(x)]);
        }
        53769 => {
            let x = place(&mut g, &named("Opt"), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, B));
            spell(&mut g, c, vec![Target::Object(x)]);
        }
        _ => {
            let src = place(&mut g, &c.def, A, BF);
            if c.id == 65657 {
                stage(&mut g, src, false, 0, vec![]);
                solve(&mut g);
                assert!(g.stack.is_empty());
            } else {
                if matches!(c.id, 69612 | 69613) {
                    let host = test(&mut g, B, Creature);
                    attach(&mut g, src, host);
                }
                stage(&mut g, src, true, 0, vec![]);
            }
        }
    }
    let d = CardDefinitionBuilder::new(CardId::new(), "Private land")
        .card_types(vec![Land])
        .shroud()
        .build();
    let lands = (0..limit)
        .map(|_| {
            let l = place(&mut g, &d, B, BF);
            g.tap(l);
            l
        })
        .collect::<Vec<_>>();
    if c.id == 65657 {
        at(&mut g, Step::End);
    }
    let entry = g.stack.last().unwrap();
    assert!(
        entry
            .targets
            .iter()
            .all(|t| !matches!(t,Target::Object(id) if lands.contains(id)))
    );
    for n in if matches!(c.id, 47858 | 69612 | 53769) {
        vec![0, 1, limit]
    } else {
        vec![limit]
    } {
        let mut h = g.clone();
        resolve_stack_entry_with(&mut h, &mut Pick(n))
            .unwrap()
            .expect_complete();
        assert_eq!(lands.iter().filter(|&&x| !h.is_tapped(x)).count(), n);
    }
}
fn own(c: &Case) {
    let mut g = game();
    let room = matches!(c.id, 15673 | 15689);
    let src = place(
        &mut g,
        if room {
            c.faces.last().unwrap()
        } else {
            &c.def
        },
        A,
        BF,
    );
    let x = match c.id {
        15673 | 15689 => {
            g.mark_room_fully_unlocked(src);
            if c.id == 15689 {
                place(&mut g, &named("Colossus of Sardia"), A, BF)
            } else {
                test(&mut g, A, Creature)
            }
        }
        34625 => {
            let x = test(&mut g, A, Creature);
            g.add_counters(x, CounterType::PlusOnePlusOne, 1).unwrap();
            x
        }
        50458 => test(&mut g, A, Creature),
        71672 => test(&mut g, A, Artifact),
        71701 => {
            let x = test(&mut g, A, Land);
            attach(&mut g, src, x);
            x
        }
        _ => src,
    };
    let y = test(&mut g, B, Land);
    let spare = test(
        &mut g,
        A,
        if c.id == 34625 { Creature } else { Enchantment },
    );
    let l = test(&mut g, A, Land);
    for id in [x, y, spare, l] {
        g.tap(id);
    }
    tick(&mut g);
    assert_eq!(g.turn.active_player, B);
    assert!(!g.is_tapped(x) && !g.is_tapped(y));
    assert!(g.is_tapped(spare));
    assert_eq!(g.is_tapped(l), c.id != 50458);
}
fn duration(g: &mut GameState, id: ObjectId, changed: bool, already: bool) {
    let p = g.current_controller(id).unwrap();
    if changed {
        let other = if p == A { B } else { A };
        g.set_current_controller(id, other).unwrap();
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_controller(id), Some(other));
    }
    let now = g.current_controller(id).unwrap();
    if already {
        g.untap(id)
    } else {
        g.tap(id);
    }
    g.combat = None;
    if now == A {
        tick(g);
    }
    tick(g);
    assert_eq!(g.turn.active_player, now);
    assert_eq!(g.is_tapped(id), !already, "first affected step");
    g.tap(id);
    tick(g);
    tick(g);
    assert!(!g.is_tapped(id), "expires after one applicable step");
}
fn defer(c: &Case) {
    let mut g = game();
    let ferret = matches!(c.id, 35514 | 35515);
    let src = place(&mut g, &c.def, if ferret { A } else { B }, BF);
    let a = if ferret {
        src
    } else {
        test(&mut g, A, Creature)
    };
    let b = if ferret || matches!(c.id, 58476..=58478) {
        test(&mut g, B, Creature)
    } else {
        src
    };
    if matches!(c.id, 58476..=58478) {
        attach(&mut g, src, b);
    }
    let mut bs = vec![b];
    if c.id == 72755 {
        bs.push(place(&mut g, &c.def, B, BF));
    }
    let q = blocks(&mut g, a, &bs);
    if ferret {
        stack(&mut g, q);
        while !g.stack.is_empty() {
            solve(&mut g);
        }
        at(&mut g, Step::EndCombat);
    } else {
        if c.id == 58478 {
            g.untap(a);
        }
        assert_eq!(q.entries.len(), bs.len());
        stack(&mut g, q);
    }
    assert!(!g.stack.is_empty());
    while !g.stack.is_empty() {
        solve(&mut g);
    }
    if c.id == 11760 {
        g.move_object_by_effect(src, Zone::Graveyard).unwrap();
    }
    if c.id == 58478 {
        assert!(!g.is_tapped(a));
    }
    duration(
        &mut g,
        if ferret { b } else { a },
        matches!(c.id, 35515 | 37828 | 58477 | 74057),
        matches!(c.id, 35514 | 37827 | 58476 | 74056),
    );
}
fn lock(c: &Case) {
    let mut g = game();
    let a = test(&mut g, A, Creature);
    let b = test(&mut g, B, Creature);
    match c.id {
        6117 | 6124 => {
            let src = place(&mut g, &c.def, A, BF);
            if c.id == 6124 {
                g.tap(b);
                g.object_mut(src)
                    .unwrap()
                    .snow_mana_spent_to_cast
                    .add(ironsmith::ManaSymbol::Blue, 1);
            }
            stage(&mut g, src, true, 0, vec![Target::Object(b)]);
            valid(&g);
            solve(&mut g);
            assert!(g.is_tapped(b));
            tick(&mut g);
            assert_eq!(g.is_tapped(b), c.id == 6124);
        }
        6915 => {
            place(&mut g, &named("Seedborn Muse"), A, BF);
            g.tap(a);
            spell(&mut g, c, vec![Target::Player(B)]);
            g.stack.last_mut().unwrap().chosen_modes = Some(vec![1]);
            solve(&mut g);
            let late = test(&mut g, B, Creature);
            g.tap(late);
            tick(&mut g);
            assert_eq!(g.turn.active_player, B);
            assert!(
                g.is_tapped(late),
                "creature entering after resolution untapped"
            );
            assert!(
                g.is_tapped(a),
                "Seedborn Muse untapped a creature during the locked step"
            );
            tick(&mut g);
            tick(&mut g);
            assert!(!g.is_tapped(late));
        }
        8372 => {
            let src = place(&mut g, &c.def, A, Zone::Hand);
            super::myriad::fund(&mut g, "7uu");
            let action = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|x| matches!(x,LegalAction::CastSpell{spell_id,..} if *spell_id==src))
                .unwrap();
            super::myriad::act(&mut g, A, action, &mut First).unwrap();
            solve(&mut g);
            let q = pend(&mut g);
            stack(&mut g, q);
            solve(&mut g);
            assert!(g.is_tapped(b));
            duration(&mut g, b, true, false);
        }
        20982 | 20984 => {
            let src = place(&mut g, &c.def, A, BF);
            g.tap(src);
            stage(&mut g, src, false, 0, vec![Target::Object(b)]);
            g.stack.last_mut().unwrap().x_value = Some(3);
            solve(&mut g);
            assert!(g.is_tapped(b));
            if c.id == 20982 {
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            } else {
                g.add_counters(b, CounterType::PlusOnePlusOne, 3).unwrap();
            }
            tick(&mut g);
            assert_eq!(g.is_tapped(b), c.id == 20984);
        }
        29226 | 29227 => {
            place(&mut g, &c.def, A, BF);
            g.tap(b);
            play(&mut g, "Island");
            let q = pend(&mut g);
            stack(&mut g, q);
            assert_eq!(g.stack[0].targets, vec![Target::Object(b)]);
            solve(&mut g);
            duration(&mut g, b, c.id == 29227, false);
        }
        36924 | 36928 | 36933 => {
            let src = place(&mut g, &c.def, A, BF);
            g.tap(b);
            stage(&mut g, src, true, 1, vec![Target::Player(B)]);
            solve(&mut g);
            if c.id == 36933 {
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            }
            let late = test(&mut g, B, Creature);
            g.tap(late);
            tick(&mut g);
            assert!(g.is_tapped(b) && !g.is_tapped(late));
        }
        62818 => {
            for _ in 0..2 {
                let src = place(&mut g, &c.def, A, BF);
                attach(&mut g, src, a);
            }
            let (t, q) = declare(&mut g, a);
            g.combat = Some(t);
            assert_eq!(q.entries.len(), 2);
            stack(&mut g, q);
            solve(&mut g);
            solve(&mut g);
            duration(&mut g, a, false, false);
        }
        _ => {
            g.player_mut(A).unwrap().life = 5;
            if matches!(c.id, 61982 | 65302) {
                let mut before = g.clone();
                spell(&mut before, c, vec![]);
                solve(&mut before);
                blocks(&mut before, a, &[b]);
                before.combat = None;
                tick(&mut before);
                tick(&mut before);
                assert!(!before.is_tapped(a));
            }
            blocks(&mut g, a, &[b]);
            assert!(g.is_tapped(a));
            spell(&mut g, c, vec![]);
            solve(&mut g);
            if matches!(c.id, 61982..=61984) {
                assert!(g.is_tapped(b));
            }
            duration(&mut g, a, matches!(c.id, 11826 | 61984), c.id == 61983);
        }
    }
}
fn play(g: &mut GameState, n: &str) -> ObjectId {
    let id = place(g, &named(n), A, Zone::Hand);
    let k = g.object(id).unwrap().stable_id;
    perform(SpecialAction::PlayLand { card_id: id }, g, A, &mut First).unwrap();
    g.find_object_by_stable_id(k).unwrap()
}
fn valid(g: &GameState) {
    assert!(
        !validate_stack_entry_targets(g, g.stack.last().unwrap())
            .unwrap()
            .2
    );
}
fn combat_damage(g: &mut GameState, c: &Case) {
    let src = place(g, &c.def, A, BF);
    let x = creature(g, "Attacker", 2, 2);
    let y = creature(g, "Second", 1, 2);
    if c.id != 44625 {
        attach(g, src, x);
    }
    let l = place(g, &named("Island"), A, BF);
    let opp = test(g, B, Land);
    for _ in 0..if c.id == 44625 { 2 } else { 1 } {
        g.untap(x);
        g.untap(y);
        g.untap(opp);
        g.remove_summoning_sickness(x);
        g.remove_summoning_sickness(y);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.mark_combat_phase_started();
        let mut cm = CombatState::default();
        let mut q = TriggerQueue::new();
        ironsmith::apply_attacker_declarations(
            g,
            &mut cm,
            &mut q,
            &[x, y].map(|creature| AttackerDeclaration {
                creature,
                target: AttackTarget::Player(B),
            }),
        )
        .unwrap();
        g.turn.step = Some(Step::DeclareBlockers);
        ironsmith::apply_blocker_declarations(g, &mut cm, &mut q, &[], B).unwrap();
        g.turn.step = Some(Step::CombatDamage);
        let events = ironsmith::execute_combat_damage_step(g, &cm, false);
        ironsmith::queue_combat_damage_triggers(g, &events, &mut q);
        assert_eq!(q.entries.len(), 1);
        stack(g, q);
        perform_activate_mana_ability(g, A, l, 0, &mut First).unwrap();
        assert!(g.is_tapped(l));
        solve(g);
        assert!(!g.is_tapped(l));
        assert_eq!(g.is_tapped(opp), c.id == 44625);
        assert_eq!(g.player(A).unwrap().mana_pool.blue, 1);
        g.empty_mana_pools().unwrap();
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    }
}
fn lands(c: &Case) {
    let mut g = game();
    if matches!(c.id, 64674 | 64675 | 44625) {
        combat_damage(&mut g, c);
        return;
    }
    let src = if c.id == 9512 {
        place(&mut g, &c.def, A, Zone::Stack)
    } else {
        place(
            &mut g,
            &c.def,
            if matches!(c.id, 5737 | 73877) { B } else { A },
            BF,
        )
    };
    match c.id {
        2049 | 2050 => {
            let mut other = g.clone();
            let x = play(&mut other, "Island");
            other.tap(x);
            assert!(pend(&mut other).entries.is_empty());
            let n = if c.id == 2050 {
                place(&mut g, &c.def, A, BF);
                2
            } else {
                1
            };
            let x = play(&mut g, "Bojuka Bog");
            assert!(g.is_tapped(x));
            let mut q = pend(&mut g);
            q.entries.retain(|t| t.source != x);
            assert_eq!(q.entries.len(), n);
            stack(&mut g, q);
            for _ in 0..n {
                assert!(g.is_tapped(x));
                solve(&mut g);
                assert!(!g.is_tapped(x));
                g.tap(x);
            }
        }
        5376 => {
            g.tap(src);
            for _ in 0..3 {
                let available = |g: &GameState| {
                    ironsmith::compute_legal_actions(g, A)
                        .unwrap()
                        .into_iter()
                        .find(
                            |a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src),
                        )
                };
                g.turn.priority_player = Some(A);
                assert!(available(&g).is_none());
                super::myriad::fund(&mut g, "3");
                let a = available(&g).unwrap();
                super::myriad::act(&mut g, A, a, &mut First).unwrap();
                assert!(g.is_tapped(src));
                solve(&mut g);
                assert!(!g.is_tapped(src));
                g.tap(src);
            }
        }
        5737 => {
            let a = creature(&mut g, "Host", 1, 2);
            attach(&mut g, src, a);
            let l = test(&mut g, A, Land);
            let o = test(&mut g, B, Land);
            g.tap(l);
            g.tap(o);
            let (t, q) = declare(&mut g, a);
            g.combat = Some(t);
            stack(&mut g, q);
            solve(&mut g);
            assert!(!g.is_tapped(l) && g.is_tapped(o));
        }
        6088 => {
            let l = place(&mut g, &named("Island"), B, BF);
            g.remove_summoning_sickness(src);
            assert!(perform_activate_mana_ability(&mut g, A, src, 0, &mut First).is_err());
            g.tap(l);
            perform_activate_mana_ability(&mut g, A, src, 0, &mut First).unwrap();
            assert!(!g.is_tapped(l));
            assert_eq!(g.player(A).unwrap().mana_pool.blue, 1);
        }
        9512 | 11517 | 62925 => {
            let l = test(&mut g, A, Land);
            let e = test(&mut g, A, Enchantment);
            if c.id == 9512 {
                g.push_to_stack(StackEntry::new(src, A));
            } else {
                at(&mut g, Step::End);
            }
            for tapped in [false, true] {
                let mut h = g.clone();
                if tapped {
                    h.tap(l);
                }
                solve(&mut h);
                match c.id {
                    9512 => assert_eq!(h.battlefield.contains(&e), tapped),
                    11517 => assert_eq!(h.player(A).unwrap().life, if tapped { 20 } else { 19 }),
                    _ => assert_eq!(h.battlefield.contains(&l), tapped),
                }
            }
        }
        9565..=9567 | 39665 => {
            let x = test(&mut g, B, Land);
            if c.id == 9567 {
                g.tap(x);
            }
            if c.id == 9566 {
                use ironsmith::ability::ActivatedAbilityRuntimeExt;
                let abs = g.current_abilities(src).unwrap();
                let action = abs
                    .iter()
                    .find_map(|a| match &a.kind {
                        AbilityKind::Activated(t) => Some(t),
                        _ => None,
                    })
                    .unwrap();
                assert!(!action.is_runtime_mana_ability(&g, src, A));
            }
            stage(&mut g, src, false, 0, vec![Target::Object(x)]);
            if c.id == 39665 {
                g.stack.last_mut().unwrap().chosen_modes = Some(vec![0]);
            } else {
                g.stack.last_mut().unwrap().x_value = Some(1);
            }
            valid(&g);
            solve(&mut g);
            assert!(!g.is_tapped(x));
        }
        22348 => {
            let am = place(&mut g, &named("Amulet of Vigor"), A, BF);
            for _ in 0..3 {
                test(&mut g, A, Land);
            }
            place(&mut g, &named("Forest"), A, Zone::Library);
            stage(&mut g, src, false, 0, vec![]);
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            solve(&mut g);
            assert!(pend(&mut g).entries.iter().any(|t| t.source == am));
            assert!(!g.battlefield.iter().any(|&x| g.is_tapped(x)));
        }
        39303 | 48228 => {
            let mut ls = vec![];
            for p in [A, B] {
                let l = place(&mut g, &named("Tropical Island"), p, BF);
                g.tap(l);
                ls.push(l);
            }
            let other = test(&mut g, A, Land);
            g.tap(other);
            stage(&mut g, src, false, 0, vec![]);
            solve(&mut g);
            assert!(ls.iter().all(|&l| !g.is_tapped(l)));
            assert!(g.is_tapped(other));
        }
        73877 | 75519 | 75521 => {
            let x = place(&mut g, &named("Snow-Covered Island"), A, BF);
            if c.id == 73877 {
                perform_activate_mana_ability(&mut g, A, x, 0, &mut First).unwrap();
                let q = pend(&mut g);
                assert_eq!(q.entries.len(), 1);
                stack(&mut g, q);
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
                solve(&mut g);
            } else {
                // Go through the priority loop so mana triggers are processed
                // immediately, without draining the trigger queue by hand.
                let action = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
                    .unwrap();
                super::myriad::act(&mut g, A, action, &mut First).unwrap();
                assert!(g.is_tapped(x));
                assert!(
                    g.stack.is_empty(),
                    "triggered mana ability must not use the stack"
                );
                assert_eq!(g.player(A).unwrap().mana_pool.blue, 2);
            }
            duration(&mut g, x, c.id == 75521, c.id == 75519);
        }
        _ => unreachable!(),
    }
}
fn ready(c: &Case) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Able")
        .card_types(vec![Creature])
        .subtypes(vec![Subtype::Griffin, Subtype::Elf])
        .power_toughness(PowerToughness::fixed(2, 3))
        .build();
    let x = place(&mut g, &d, A, BF);
    assert!(!g.is_tapped(x));
    match c.id {
        19333 => {
            let id = place(&mut g, &c.def, A, BF);
            g.tap(id);
            let card = place(&mut g, &d, A, Zone::Graveyard);
            stage(&mut g, id, false, 0, vec![Target::Object(card)]);
            assert!(g.is_tapped(id));
            solve(&mut g);
            assert!(!g.is_tapped(id));
            assert_eq!(g.exile.len(), 1);
        }
        33057 => {
            for ty in [Creature, Land, Artifact] {
                let mut h = g.clone();
                let t = test(&mut h, A, ty);
                spell(&mut h, c, vec![Target::Object(t)]);
                valid(&h);
                solve(&mut h);
                assert!(!h.is_tapped(t));
                place(&mut h, &d, A, Zone::Library);
                tick(&mut h);
                at(&mut h, Step::Upkeep);
                solve(&mut h);
                assert_eq!(h.player(A).unwrap().hand.len(), 1);
            }
        }
        41787 => {
            let src = place(&mut g, &c.def, A, BF);
            for target in [src, x] {
                let mut h = g.clone();
                if target == src {
                    h.tap(target);
                }
                stage(&mut h, src, true, 0, vec![Target::Object(target)]);
                valid(&h);
                solve(&mut h);
                assert!(!h.is_tapped(target));
            }
        }
        _ => {
            match c.id {
                51843 => spell(&mut g, c, vec![]),
                59257 => {
                    let s = place(&mut g, c.faces.last().unwrap(), A, Zone::Stack);
                    g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
                }
                _ => {
                    let src = place(&mut g, &c.def, A, BF);
                    if c.id == 28570 {
                        stage(&mut g, src, true, 0, vec![Target::Player(A)]);
                    } else {
                        stage(
                            &mut g,
                            src,
                            false,
                            usize::from(c.id == 28768),
                            vec![Target::Object(x)],
                        );
                    }
                }
            }
            valid(&g);
            solve(&mut g);
            assert!(!g.is_tapped(x));
            let (p, t) = match c.id {
                51843 => (3, 6),
                28570 | 59257 => (4, 5),
                _ => (3, 4),
            };
            assert_eq!(
                (g.current_power(x), g.current_toughness(x)),
                (Some(p), Some(t))
            );
        }
    }
}
fn mass(c: &Case) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Dragon")
        .card_types(vec![Creature])
        .subtypes(vec![Subtype::Dragon])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let x = place(&mut g, &d, A, BF);
    let y = place(&mut g, &d, B, BF);
    let spare = test(&mut g, A, Land);
    g.tap(spare);
    match c.id {
        6945 => {
            let a = test(&mut g, A, Artifact);
            let b = test(&mut g, B, Artifact);
            g.tap(a);
            g.tap(b);
            spell(&mut g, c, vec![]);
            solve(&mut g);
            assert!(!g.is_tapped(a) && !g.is_tapped(b));
        }
        13231 => {
            let src = place(&mut g, &c.def, A, BF);
            g.tap(x);
            g.tap(y);
            let (combat, q) = declare(&mut g, src);
            g.combat = Some(combat);
            stack(&mut g, q);
            solve(&mut g);
            assert!(g.is_tapped(src) && g.is_tapped(y) && !g.is_tapped(x));
        }
        22384 | 22385 => {
            struct Face(bool);
            impl DecisionMaker for Face {
                fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
                    self.0
                }
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if c.options.len() == 2 {
                        vec![c.options[usize::from(self.0)].index]
                    } else {
                        First.decide_options(g, c)
                    }
                }
            }
            place(&mut g, &c.def, A, BF);
            g.tap(y);
            let dead = place(&mut g, &d, A, BF);
            g.move_object_by_effect(dead, Zone::Graveyard).unwrap();
            let q = pend(&mut g);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 1);
            assert!(
                g.stack[0].chosen_modes.is_none(),
                "Faces of the Past asks for the choice before resolution"
            );
            let mut outcomes = vec![];
            for pick in [true, false] {
                let mut h = g.clone();
                resolve_stack_entry_with(&mut h, &mut Face(pick))
                    .unwrap()
                    .expect_complete();
                assert_eq!(h.is_tapped(x), h.is_tapped(y));
                outcomes.push(h.is_tapped(x));
            }
            assert_ne!(outcomes[0], outcomes[1]);
        }
        36085 => {
            g.tap(x);
            g.tap(y);
            let src = place(&mut g, &c.def, A, BF);
            stage(&mut g, src, true, 0, vec![]);
            solve(&mut g);
            assert!(!g.is_tapped(x) && !g.is_tapped(y));
            assert_eq!(g.current_controller(y), Some(A));
        }
        74571 => {
            let z = test(&mut g, A, Creature);
            let other = test(&mut g, A, Creature);
            g.tap(other);
            for a in [x, z] {
                let _ = declare(&mut g, a);
                assert!(g.is_tapped(a));
            }
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            spell(&mut g, c, vec![]);
            solve(&mut g);
            assert!(!g.is_tapped(x) && !g.is_tapped(z) && g.is_tapped(other));
        }
        _ => unreachable!(),
    }
    assert!(g.is_tapped(spare));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "ready" => ready(c),
        "mass" => mass(c),
        "lands" => lands(c),
        "own" => own(c),
        "untap" => untap(c),
        "defer" => defer(c),
        "lock" => lock(c),
        _ => unreachable!(),
    }
}
