//! Compare individual controllers and shared team results in four seats.
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library as Lib};
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CombatState, DecisionMaker, Effect,
    LegalAction, ManaCost, OptionalCostsPaid, StackEntry, Step, Subtype, Target, TriggerQueue,
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
const C: PlayerId = PlayerId(2);
const D: PlayerId = PlayerId(3);
fn table(team: bool) -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    if team {
        g.enable_two_headed_giant(vec![vec![A, B], vec![C, D]])
            .unwrap();
    }
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn named(name: &str) -> CardDefinition {
    let route = name.to_ascii_lowercase().replace(",", "").replace(' ', "-");
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn unit() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build()
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    place(g, p, &unit())
}
fn pw(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(8)
        .build();
    let x = place(g, p, &d);
    g.add_counters(x, CounterType::Loyalty, 8).unwrap();
    x
}
fn entry(g: &GameState, s: ObjectId, activated: bool, n: usize, ts: Vec<Target>) -> StackEntry {
    let (i, es) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects)),
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects)),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    let obj = g.object(s).unwrap();
    StackEntry::ability(s, g.current_controller(s).unwrap(), es)
        .with_ability_index(i)
        .with_source_info(obj.stable_id, obj.name.to_string())
        .with_targets(ts)
}
fn stage(g: &mut GameState, s: ObjectId, act: bool, n: usize, ts: Vec<Target>) {
    let e = entry(g, s, act, n, ts);
    g.push_to_stack(e);
    resolve(g, true);
}
fn attack(g: &mut GameState, pairs: &[(ObjectId, At)]) -> Result<TriggerQueue, String> {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.refresh_continuous_state().unwrap();
    let mut co = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = pairs
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut co, &mut q, &ds, &mut Pick::default())
        .map_err(|e| format!("{e:?}"))?;
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    Ok(q)
}
fn legal(g: &GameState, ds: &[(ObjectId, ObjectId)]) -> bool {
    let mut h = g.clone();
    h.turn.step = Some(Step::DeclareBlockers);
    let mut co = h.combat.take().unwrap();
    h.combat = Some(co.clone());
    declare_blockers(&h, &mut co, ds.to_vec()).is_ok()
}
use ironsmith::combat_state::declare_blockers;
const ALL: [PlayerId; 4] = [A, B, C, D];
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap()
}
fn pools(g: &GameState, a: i32, b: i32) {
    assert_eq!(ALL.map(|p| g.player(p).unwrap().life), [a, a, b, b]);
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn card(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&unit(), p, z)
}
fn typed(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    let mut d = unit();
    d.card.subtypes = vec![t].into();
    place(g, p, &d)
}
fn resource(g: &mut GameState, p: PlayerId, z: Zone, n: u32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Resource")
        .card_types(vec![CardType::Artifact])
        .mana_cost(ManaCost::from_generic(n))
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn step(g: &mut GameState, p: PlayerId, t: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = if t == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(t);
    refresh(g);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
#[derive(Default)]
struct Pick {
    ts: Vec<Target>,
    forbid: Option<Target>,
    who: Option<PlayerId>,
    seat: Option<PlayerId>,
    asked: Vec<PlayerId>,
    answers: Vec<PlayerId>,
    skip: bool,
    chosen: Vec<ObjectId>,
    fixed: bool,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        self.answers.push(c.player);
        if self.fixed {
            assert_eq!(g.battlefield.len(), 4);
            return c.can_accept && c.player != C;
        }
        !self.skip && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.answers.push(c.player);
        assert!(self.answers.len() < 20);
        if self.fixed {
            assert_eq!(g.battlefield.len(), 4);
        }
        if let Some(i) = self
            .chosen
            .iter()
            .position(|x| c.candidates.iter().any(|o| o.legal && o.id == *x))
        {
            return vec![self.chosen.remove(i)];
        }
        let n = if self.skip || self.fixed && c.player == C {
            c.min
        } else {
            c.max.unwrap_or(1)
        };
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(n)
            .map(|o| o.id)
            .collect()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(p) = self.seat {
            if !c.player_choices.is_empty() {
                self.asked.push(c.player);
                return vec![c.player_choices.iter().position(|&y| y == p).unwrap()];
            }
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == g.player(p).unwrap().name.to_string())
            {
                self.asked.push(c.player);
                return vec![o.index];
            }
        }
        if self.skip {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.to_lowercase().contains("lose"))
            {
                self.answers.push(c.player);
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(p) = self.who {
            assert_eq!(c.player, p);
        }
        self.asked.push(c.player);
        if let Some(t) = &self.forbid {
            assert!(!c.requirements.iter().any(|r| r.legal_targets.contains(t)))
        }
        if self.ts.is_empty() {
            return First.decide_targets(g, c);
        }
        let t = self.ts.remove(0);
        assert!(
            c.requirements[0].legal_targets.contains(&t),
            "missing legal target {t:?}"
        );
        vec![t]
    }
}
fn pop(g: &mut GameState, d: &mut Pick) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    refresh(g)
}
fn resolve(g: &mut GameState, yes: bool) {
    pop(
        g,
        &mut Pick {
            skip: !yes,
            ..Default::default()
        },
    )
}
fn watch(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, n: usize, d: &mut Pick) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap();
}
fn check(g: &mut GameState, q: TriggerQueue, s: ObjectId, n: usize) {
    watch(g, q, s, n, &mut Pick::default());
}
fn cast(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A).with_targets(ts));
}
fn block(g: &mut GameState, b: ObjectId, x: ObjectId) -> bool {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut co = g.combat.take().unwrap();
    let r = apply_multiplayer_blocker_declarations(
        g,
        &mut co,
        &mut TriggerQueue::new(),
        &[BlockerDeclaration {
            blocker: b,
            blocking: x,
        }],
    );
    g.combat = Some(co);
    r.is_ok()
}
fn can(g: &GameState, p: PlayerId, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn kicked(g: &mut GameState, c: &Case) -> ObjectId {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
    paid.pay_times(0, 1);
    assert!(paid.was_kicked());
    g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
    g.push_to_stack(StackEntry::new(id, A).with_optional_costs_paid(paid));
    id
}
fn attacking(c: &Case) {
    for extra in [false, true] {
        let mut g = table(true);
        let x = body(&mut g, A);
        let y = body(&mut g, B);
        let a = body(&mut g, C);
        let b = body(&mut g, D);
        let mut ds = vec![(x, At::Player(C))];
        if extra {
            ds.push((y, At::Player(D)))
        }
        match c.id {
            71598 => {
                place(&mut g, C, c.faces.last().unwrap());
                let spell = resource(&mut g, A, Hand, 0);
                let target = At::Planeswalker(pw(&mut g, if extra { C } else { D }));
                attack(&mut g, &[(x, target)]).unwrap();
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                g.turn.priority_player = Some(A);
                g.combat = None;
                refresh(&mut g);
                g.update_cant_effects();
                assert_eq!(can(&g, A, spell), !extra);
            }
            11737 => {
                attack(&mut g, &ds).unwrap();
                let s = kicked(&mut g, c);
                let key = g.object(s).unwrap().stable_id;
                resolve(&mut g, true);
                let x = g.find_object_by_stable_id(key).unwrap();
                let q = drain(&mut g);
                watch(
                    &mut g,
                    q,
                    x,
                    1,
                    &mut Pick {
                        ts: vec![P(C)],
                        ..Default::default()
                    },
                );
                resolve(&mut g, true);
                pools(&g, 30, 30 - ds.len() as i32);
            }
            _ => {
                let s = place(&mut g, A, &c.def);
                ds[0].0 = s;
                if c.id == 4775 {
                    g.set_monarch(Some(C)).unwrap();
                }
                if c.id == 21078 {
                    resource(&mut g, A, Hand, 2);
                }
                let q = attack(&mut g, &ds).unwrap();
                match c.id {
                    4775 => {
                        assert!(!legal(&g, &[(a, s)]));
                        assert!(legal(&g, &[(b, s)]));
                    }
                    21078 => {
                        check(&mut g, q, s, 1);
                        resolve(&mut g, true);
                        assert_eq!(g.stack.len(), usize::from(extra));
                        assert_eq!(hand(&g, A), usize::from(!extra));
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}
fn deal(g: &mut GameState) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let ev = ironsmith::execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn damage(c: &Case) {
    for flag in [false, true] {
        let mut g = table(true);
        if c.id == 47727 {
            let s = place(&mut g, A, &c.def);
            for p in ALL {
                card(&mut g, p, Hand);
            }
            cast(
                &mut g,
                &named(if flag {
                    "Flame Rift"
                } else {
                    "Volcanic Fallout"
                }),
                vec![],
            );
            resolve(&mut g, true);
            let n = if flag { 2 } else { 0 };
            let q = drain(&mut g);
            check(&mut g, q, s, n);
            for _ in 0..n {
                resolve(&mut g, true);
            }
            assert_eq!(
                ALL.map(|p| hand(&g, p)),
                if flag { [1, 1, 0, 0] } else { [1, 1, 1, 1] }
            );
            continue;
        }
        let defending = matches!(c.id, 13162 | 61073);
        let s = place(&mut g, if defending { C } else { A }, &c.def);
        match c.id {
            549 => {
                let xs = [A, B, B].map(|p| typed(&mut g, p, Subtype::Pirate));
                let z = body(&mut g, C);
                body(&mut g, D);
                attack(
                    &mut g,
                    &[
                        (xs[0], At::Player(C)),
                        (xs[1], At::Player(C)),
                        (xs[2], At::Player(if flag { C } else { D })),
                    ],
                )
                .unwrap();
                deal(&mut g);
                let q = step(&mut g, A, Step::End);
                watch(
                    &mut g,
                    q,
                    s,
                    1,
                    &mut Pick {
                        ts: vec![O(z)],
                        ..Default::default()
                    },
                );
                assert_eq!(g.stack.len(), usize::from(flag));
                if flag {
                    resolve(&mut g, true);
                    assert_eq!(g.current_controller(z), Some(A));
                }
            }
            13162 | 61073 => {
                let x = body(&mut g, A);
                if c.id == 13162 {
                    g.tap(s);
                }
                attack(&mut g, &[(x, At::Player(C))]).unwrap();
                if c.id == 61073 {
                    assert!(block(&mut g, s, x));
                }
                let q = deal(&mut g);
                check(&mut g, q, s, 1);
                let p = if flag { B } else { A };
                let mut d = Pick {
                    seat: Some(p),
                    ..Default::default()
                };
                pop(&mut g, &mut d);
                assert_eq!(d.asked, [C]);
                if c.id == 13162 {
                    assert_eq!(g.current_controller(s), Some(p));
                    assert!(!g.is_tapped(s));
                } else {
                    pools(&g, 27, 33);
                }
            }
            56989 => {
                resource(&mut g, C, Hand, 2);
                resource(&mut g, D, Hand, if flag { 2 } else { 3 });
                card(&mut g, B, Hand);
                attack(&mut g, &[(s, At::Player(C))]).unwrap();
                let q = deal(&mut g);
                check(&mut g, q, s, 1);
                assert!(g.can_review_teammate_hand(C, D) && g.can_review_teammate_hand(D, C));
                assert!(!g.can_review_teammate_hand(A, C));
                resolve(&mut g, true);
                assert_eq!(ALL.map(|p| hand(&g, p)), [0, 1, 0, 0]);
                pools(
                    &g,
                    30,
                    30 - g.current_power(s).unwrap() - if flag { 4 } else { 3 },
                );
            }
            _ => unreachable!(),
        }
    }
}
fn enter(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Hand);
    let key = g.object(id).unwrap().stable_id;
    let r = g.move_object_with_etb_processing(id, BF).unwrap();
    assert!(!r.pending && r.programs.is_empty());
    refresh(g);
    g.find_object_by_stable_id(key).unwrap()
}
fn etb(c: &Case) {
    for p in ALL {
        let mut g = table(true);
        place(&mut g, A, &c.def);
        let d = CardDefinitionBuilder::new(CardId::new(), "Messenger")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Bird])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_trigger(
                Trigger::this_enters_battlefield(),
                vec![Effect::gain_life(1)],
            )
            .build();
        let x = enter(&mut g, p, &d);
        let q = drain(&mut g);
        let n = if p == A {
            2
        } else if c.id == 19908 && g.are_opponents(A, p) {
            0
        } else {
            1
        };
        check(&mut g, q, x, n);
        for _ in 0..n {
            resolve(&mut g, true)
        }
        if p == A || p == B {
            pools(&g, 30 + n as i32, 30)
        } else {
            pools(&g, 30, 30 + n as i32)
        }
    }
}
fn team(c: &Case) {
    for flag in [false, true] {
        let mut g = table(true);
        if c.id == 56759 {
            let total = if flag { 29 } else { 30 };
            g.write_life_total(C, total);
            let id = kicked(&mut g, c);
            let ev = ironsmith::TriggerEvent::new_with_provenance(
                ironsmith::events::SpellCastEvent::from_completed_cast(id, A, Hand, &g),
                Default::default(),
            );
            let mut q = TriggerQueue::new();
            q.entries.extend(ironsmith::check_triggers(&g, &ev));
            check(&mut g, q, id, 1);
            resolve(&mut g, true);
            pools(&g, 0, if flag { -1 } else { 0 });
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(
                ALL.iter()
                    .all(|&p| !g.player(p).unwrap().is_in_game() && !g.player(p).unwrap().has_won)
            );
            continue;
        }
        if c.id == 50974 {
            let land = place(&mut g, A, &named("Island"));
            let s = enter(&mut g, A, &c.def);
            let q = drain(&mut g);
            check(&mut g, q, s, 1);
            resolve(&mut g, flag);
            let q = drain(&mut g);
            check(&mut g, q, s, usize::from(flag));
            if flag {
                resolve(&mut g, true);
            }
            assert_eq!(g.battlefield.contains(&land), !flag);
            pools(&g, 30, if flag { 26 } else { 30 });
            continue;
        }
        let s = place(&mut g, if c.id == 31179 && flag { B } else { A }, &c.def);
        match c.id {
            18020 => {
                let x = body(&mut g, C);
                let y = body(&mut g, D);
                let p = if flag { C } else { D };
                stage(&mut g, s, true, 2, vec![P(p)]);
                assert_eq!(g.is_tapped(x), flag);
                assert_eq!(g.is_tapped(y), !flag);
                for seat in [C, D] {
                    assert_eq!(g.pending_step_skips(seat, Step::Untap), 1)
                }
                assert!(g.consume_step_skip(C, Step::Untap));
                assert!(!g.consume_step_skip(D, Step::Untap));
            }
            26716 => {
                stage(&mut g, s, true, 2, vec![]);
                assert_eq!(g.command_zone.len(), 1);
                if !flag {
                    g.stage_initial_controller_for_assembly(s, B);
                    refresh(&mut g);
                    assert_eq!(g.current_controller(s), Some(B));
                }
                for p in [A, B] {
                    assert_eq!(g.can_lose_game(p), !flag)
                }
                for p in [C, D] {
                    assert_eq!(g.can_win_game(p), !flag)
                }
            }
            31179 => {
                let player = if flag { B } else { A };
                for n in [0, 1] {
                    let mut h = g.clone();
                    h.create_object_from_definition(&named("Forest"), player, Lib);
                    stage(&mut h, s, true, n, vec![]);
                    assert_eq!(h.current_controller(s), Some(if flag { A } else { D }));
                    assert_eq!(hand(&h, player), n);
                }
            }
            33128 => {
                let mut xs = vec![s];
                for p in [B, C, D] {
                    xs.push(body(&mut g, p));
                }
                stage(&mut g, s, false, 0, vec![]);
                for (id, p) in xs.iter().zip([B, C, D, A]) {
                    assert_eq!(g.current_controller(*id), Some(p));
                }
            }
            33231 => {
                let n = if flag { 3 } else { 1 };
                for _ in 0..n {
                    g.mark_mutated(s);
                }
                stage(&mut g, s, false, 0, vec![]);
                pools(&g, 30 + n, 30 - 2 * n);
            }
            42527 => {
                g.set_chosen_named_option(s, "Phyrexian".into());
                for _ in 0..if flag { 15 } else { 14 } {
                    resource(&mut g, A, GY, 1);
                }
                card(&mut g, A, Lib);
                let q = step(&mut g, A, Step::End);
                watch(
                    &mut g,
                    q,
                    s,
                    1,
                    &mut Pick {
                        ts: vec![P(C)],
                        ..Default::default()
                    },
                );
                resolve(&mut g, true);
                assert_eq!(hand(&g, A), 0);
                for p in [C, D] {
                    assert_eq!(g.player(p).unwrap().has_lost, flag);
                }
            }
            45157 => {
                pw(&mut g, C);
                if !flag {
                    pw(&mut g, D);
                }
                stage(&mut g, s, true, 2, vec![]);
                for p in [C, D] {
                    assert_eq!(g.player(p).unwrap().has_lost, flag);
                }
            }
            53017 => {
                if flag {
                    typed(&mut g, A, Subtype::Cleric);
                }
                let x = body(&mut g, A);
                refresh(&mut g);
                g.move_object_by_effect(x, GY).unwrap();
                let q = drain(&mut g);
                check(&mut g, q, s, usize::from(flag));
                if flag {
                    resolve(&mut g, true);
                }
                pools(&g, if flag { 31 } else { 30 }, if flag { 28 } else { 30 });
            }
            69815 => {
                g.write_life_total(D, if flag { 13 } else { 14 });
                let q = step(&mut g, A, Step::Upkeep);
                check(&mut g, q, s, 1);
                resolve(&mut g, true);
                if flag {
                    for p in [C, D] {
                        assert!(g.player(p).unwrap().has_lost)
                    }
                } else {
                    pools(&g, 32, 16)
                }
            }
            _ => unreachable!(),
        }
    }
}
fn leave(g: &mut GameState, p: PlayerId) {
    assert!(g.leave_game(p).unwrap());
    refresh(g);
}
fn depart(c: &Case) {
    for dies in [false, true] {
        let mut g = table(false);
        let (x, restore) = match c.id {
            3845 => {
                let s = place(&mut g, A, &c.def);
                let restore = body(&mut g, C);
                let dead = card(&mut g, B, GY);
                let key = g.object(dead).unwrap().stable_id;
                stage(&mut g, s, true, 1, vec![O(dead)]);
                stage(&mut g, s, true, 2, vec![P(C)]);
                assert_eq!(g.current_controller(restore), Some(A));
                (g.find_object_by_stable_id(key).unwrap(), Some(restore))
            }
            42412 => {
                let x = body(&mut g, B);
                let key = g.object(x).unwrap().stable_id;
                let s = place(&mut g, A, &c.def);
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                refresh(&mut g);
                g.move_object_by_effect(x, GY).unwrap();
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                let q = drain(&mut g);
                assert_eq!(q.entries.len(), 1);
                let mut q = q;
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                resolve(&mut g, true);
                (g.find_object_by_stable_id(key).unwrap(), None)
            }
            _ => {
                let x = place(&mut g, B, &c.def);
                g.stage_initial_controller_for_assembly(x, A);
                refresh(&mut g);
                (x, None)
            }
        };
        assert!(g.battlefield.contains(&x));
        assert_eq!(g.current_controller(x), Some(A));
        assert_eq!(g.object(x).unwrap().owner, B);
        let key = g.object(x).unwrap().stable_id;
        if dies && matches!(c.id, 3845 | 42412) {
            leave(&mut g, B);
            assert!(!g.battlefield.contains(&x));
            assert!(
                !g.exile
                    .iter()
                    .any(|&id| g.object(id).unwrap().stable_id == key)
            );
            continue;
        }
        if dies {
            g.move_object_by_effect(x, GY).unwrap();
        }
        leave(&mut g, A);
        if let Some(y) = restore {
            assert_eq!(g.current_controller(y), Some(C));
        }
        let mut q = drain(&mut g);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert!(g.stack.iter().all(|e| e.controller != A));
        let y = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(y).unwrap().zone, if dies { GY } else { Exile });
    }
}
fn upkeep(c: &Case) {
    let mut g = table(false);
    let s = place(&mut g, A, &c.def);
    if c.id == 40565 {
        g.add_counters(s, CounterType::Growth, 2).unwrap();
        for p in ALL {
            for _ in 0..2 {
                card(&mut g, p, Lib);
            }
            let q = step(&mut g, p, Step::Draw);
            let n = usize::from(p != A);
            check(&mut g, q, s, n);
            if n == 1 {
                resolve(&mut g, true);
            }
            assert_eq!(hand(&g, p), 2 * n);
            assert_eq!(g.player(p).unwrap().life, 20 - 2 * n as i32);
        }
        return;
    }
    let xs = [B, C, D].map(|p| {
        if c.id == 13385 {
            resource(&mut g, p, BF, 1)
        } else {
            body(&mut g, p)
        }
    });
    for p in ALL {
        if p == A && c.id != 21106 {
            continue;
        }
        let mut h = g.clone();
        h.turn.turn_number += p.0 as u32;
        let mut q = step(&mut h, A, Step::Upkeep);
        q.entries.retain(|e| e.source == s);
        let mut d = Pick {
            ts: vec![if c.id == 21188 {
                O(xs[p.0 as usize - 1])
            } else {
                P(p)
            }],
            forbid: if c.id == 21188 {
                Some(O(s))
            } else if c.id == 13385 {
                Some(P(A))
            } else {
                None
            },
            ..Default::default()
        };
        put_triggers_on_stack_with_dm(&mut h, &mut q, &mut d).unwrap();
        assert_eq!(d.asked, [A]);
        assert!(d.ts.is_empty());
        let index = h.stack.iter().position(|e| !e.targets.is_empty()).unwrap();
        let t = h.stack.remove(index);
        h.stack.clear();
        h.push_to_stack(t);
        if c.id == 21188 {
            assert_eq!(h.stack[0].targets, [O(xs[p.0 as usize - 1])]);
        }
        resolve(&mut h, true);
        for (i, x) in xs.iter().enumerate() {
            let picked = i + 1 == p.0 as usize;
            match c.id {
                13385 => assert_eq!(h.battlefield.contains(x), !picked),
                21106 => assert_eq!(h.is_phased_out(*x), picked),
                _ => {}
            }
        }
    }
}
fn opponents(c: &Case) {
    let mut g = table(false);
    match c.id {
        11518 | 28793 => {
            let s = place(&mut g, A, &c.def);
            for p in ALL {
                let q = if c.id == 11518 {
                    let id = resource(&mut g, p, Zone::Stack, 1);
                    g.push_to_stack(StackEntry::new(id, p));
                    let e = ironsmith::TriggerEvent::new_with_provenance(
                        ironsmith::events::SpellCastEvent::from_completed_cast(id, p, Hand, &g),
                        Default::default(),
                    );
                    let mut q = TriggerQueue::new();
                    q.entries.extend(ironsmith::check_triggers(&g, &e));
                    q
                } else {
                    let x = body(&mut g, p);
                    g.move_object_by_effect(x, GY).unwrap();
                    drain(&mut g)
                };
                check(&mut g, q, s, usize::from(p != A));
                if p != A {
                    resolve(&mut g, true);
                }
                if c.id == 11518 {
                    assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), p.0 as u32);
                    resolve(&mut g, true);
                } else {
                    assert_eq!(g.player(A).unwrap().life, 20 + 4 * p.0 as i32);
                }
            }
        }
        53067 => {
            for p in [B, C, D] {
                let mut h = g.clone();
                for _ in 0..2 {
                    card(&mut h, p, Hand);
                }
                let x = body(&mut h, p);
                cast(&mut h, &c.def, vec![P(p)]);
                let mut d = Pick {
                    skip: true,
                    ..Default::default()
                };
                pop(&mut h, &mut d);
                assert!(!d.answers.is_empty() && d.answers.iter().all(|&x| x == p));
                assert!(h.battlefield.contains(&x));
                for seat in ALL {
                    assert_eq!(
                        h.player(seat).unwrap().life,
                        if seat == p { 10 } else { 20 }
                    );
                }
            }
        }
        57035 | 18818 => {
            let sea = c.id == 57035;
            let spell = g.create_object_from_definition(&c.def, A, Hand);
            let xs = [B, C, D].map(|p| body(&mut g, p));
            let ts = if sea { xs.map(O).to_vec() } else { vec![P(D)] };
            for _ in 0..10 {
                card(&mut g, A, Lib);
            }
            super::myriad::fund(&mut g, if sea { "5u" } else { "3g" });
            let action = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==spell))
                .unwrap();
            struct Aim(Vec<Target>);
            impl DecisionMaker for Aim {
                fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
                    assert_eq!(g.player(A).unwrap().library.len(), 10);
                    assert!(
                        self.0
                            .iter()
                            .all(|t| c.requirements[0].legal_targets.contains(t))
                    );
                    self.0.clone()
                }
            }
            super::myriad::act(&mut g, A, action, &mut Aim(ts.clone())).unwrap();
            assert_eq!(g.stack[0].targets, ts);
            assert_eq!(g.player(A).unwrap().library.len(), 10);
            let mut d = Pick::default();
            pop(&mut g, &mut d);
            if sea {
                assert_eq!([B, C, D].map(|p| hand(&g, p)), [1, 1, 1]);
                assert!(g.battlefield.is_empty())
            } else {
                assert!(d.answers.contains(&D));
                assert_eq!(g.battlefield.len(), 5);
            }
        }
        382 => {
            let s = place(&mut g, A, &c.def);
            let xs = [B, C, D].map(|p| body(&mut g, p));
            let q = attack(&mut g, &[(s, At::Player(B))]).unwrap();
            check(&mut g, q, s, 1);
            let mut d = Pick {
                fixed: true,
                ..Default::default()
            };
            pop(&mut g, &mut d);
            d.answers.dedup();
            assert_eq!(d.answers, [B, C, D]);
            assert_eq!(
                xs.map(|id| g.battlefield.contains(&id)),
                [false, true, false]
            );
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.current_has_subtype(x, Subtype::Zombie))
                    .count(),
                2
            );
        }
        3362 => {
            let s = place(&mut g, A, &c.def);
            for p in [B, D] {
                let x = body(&mut g, A);
                let y = body(&mut g, p);
                g.untap(s);
                super::myriad::fund(&mut g, "3");
                g.turn.priority_player = Some(A);
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
                    .unwrap();
                let mut d = Pick {
                    seat: Some(p),
                    ts: vec![O(x), O(y)],
                    ..Default::default()
                };
                super::myriad::act(&mut g, A, a, &mut d).unwrap();
                assert_eq!(g.stack[0].targets, [O(x), O(y)]);
                assert_eq!(d.asked.last(), Some(&p));
                resolve(&mut g, true);
                assert!(g.is_tapped(x) && g.is_tapped(y));
                assert_eq!(g.damage_on(y), 3);
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "attack" => attacking(c),
        "damage" => damage(c),
        "team" => team(c),
        "etb" => etb(c),
        "depart" => depart(c),
        "upkeep" => upkeep(c),
        "opponents" => opponents(c),
        _ => unreachable!(),
    }
}
