//! Cori-Steel Cutter through Crovax. Use actual trigger and payment paths
//! where a ruling concerns a choice before resolution.
use super::myriad::{act, fund};
use super::*;
use CardType::{Artifact, Creature, Enchantment, Instant, Land};
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo, ChooseSpec, CombatState,
    DecisionMaker, Effect, LegalAction, ManaCost, ObjectFilter, ObjectKind, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, OrderContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
        TextInputContext, ViewCardsContext,
    },
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    game_loop::{execute_combat_damage_step, queue_combat_damage_triggers},
    object::AttachmentTarget,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
const C: PlayerId = PlayerId(2);
#[derive(Default)]
struct Pick {
    no: bool,
    last: bool,
    select: Option<ObjectId>,
    look: usize,
    public: Vec<ObjectId>,
    target: Vec<Target>,
    ordered: bool,
    chooser: Option<PlayerId>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
        !self.no && b.can_accept
    }
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        "Creature".into()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let choices: Vec<_> = c.options.iter().filter(|o| o.legal).collect();
        if let Some(o) = choices
            .iter()
            .find(|o| o.description.eq_ignore_ascii_case("creature"))
        {
            return vec![o.index];
        }
        if self.last && c.max == 1 && !choices.is_empty() {
            return vec![choices.last().unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.chooser = Some(c.player);
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if let Some(x) = self.select
            && v.contains(&x)
        {
            return vec![x];
        }
        if self.last {
            v.reverse();
        }
        v.truncate(if self.no {
            c.min
        } else {
            c.max.unwrap_or(v.len())
        });
        v
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.target.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.target.clone()
        }
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        self.ordered = true;
        c.items.iter().rev().map(|v| v.0).collect()
    }
    fn view_cards(&mut self, _: &GameState, _: PlayerId, cards: &[ObjectId], c: &ViewCardsContext) {
        if c.public {
            self.public.extend_from_slice(cards);
        } else {
            self.look = self.look.max(cards.len());
        }
    }
}
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn probe(ty: CardType, n: u32) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), format!("Test {n}")).card_types(vec![ty]);
    if ty != Land {
        d = d.mana_cost(ManaCost::from_generic(n));
    }
    if ty == Creature {
        d = d.power_toughness(PowerToughness::fixed(2, 5));
    }
    d.build()
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn add(g: &mut GameState, t: CardType, n: u32) -> ObjectId {
    put(g, &probe(t, n), BF)
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&probe(Creature, 2), p, BF)
}
fn settle(g: &mut GameState, d: &mut Pick) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    settle(g, &mut Pick::default());
}
fn effect(g: &mut GameState, s: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    pop(g);
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) {
    let id = put(g, &c.def, Zone::Stack);
    let req = requirements(g, c.def.spell_effect.as_ref().unwrap(), A, Some(id), None);
    let mut e = StackEntry::new(id, A).with_targets(ts);
    e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    g.push_to_stack(e);
}
fn entry(g: &GameState, s: ObjectId, trig: bool, index: usize, ts: Vec<Target>) -> StackEntry {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if trig => Some((i, t.effects)),
            AbilityKind::Activated(t) if !trig => Some((i, t.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let o = g.object(s).unwrap();
    StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(ts)
}
fn ready(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
}
fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
}
fn activate(g: &mut GameState, id: ObjectId, ts: Vec<Target>) {
    g.turn.priority_player = Some(A);
    let a = ready(g, id).unwrap();
    act(
        g,
        A,
        a,
        &mut Pick {
            target: ts,
            ..Default::default()
        },
    )
    .unwrap();
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick::default()).unwrap();
}
fn pending(g: &mut GameState, x: ObjectId, n: usize) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), n);
    stack(g, q);
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = put(g, d, Hand);
    g.move_object_with_etb_processing(id, BF)
        .unwrap()
        .original
        .into_result()
        .unwrap()
        .new_id
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("state-based actions did not finish")
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.turn_number = 2;
    g.turn.step = None;
    g
}
fn attack(g: &mut GameState, x: ObjectId) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.remove_summoning_sickness(x);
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
    stack(g, q);
}
fn damage_step(g: &mut GameState, t: CombatState) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(t.clone());
    let ev = execute_combat_damage_step(g, &t, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn blocked(x: ObjectId, y: ObjectId) -> CombatState {
    let mut t = combat(x);
    t.blockers.insert(x, vec![y]);
    t.blocked_attackers.insert(x);
    t
}
fn combat(id: ObjectId) -> CombatState {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    t
}
fn step(g: &mut GameState) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn printed(g: &mut GameState, s: ObjectId, trig: bool, n: usize, targets: Vec<Target>) {
    g.push_to_stack(entry(g, s, trig, n, targets));
    pop(g)
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn earlier(c: &Case) {
    let g = &mut game();
    match c.id {
        12893 => {
            let x = body(g, A);
            let y = body(g, A);
            let z = body(g, A);
            let s = put(g, &c.def, BF);
            attach(g, s, x);
            let mut combat = combat(x);
            for id in [y, z] {
                combat.attackers.push(AttackerInfo {
                    creature: id,
                    target: AttackTarget::Player(B),
                });
            }
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareBlockers);
            g.combat = Some(combat);
            activate(g, x, vec![]);
            assert!(!g.battlefield.contains(&y) && !g.battlefield.contains(&z));
            pop(g);
            let mut h = g.clone();
            effect(&mut h, x, A, Effect::destroy(ChooseSpec::SpecificObject(x)));
            assert!(h.battlefield.contains(&x) && h.is_tapped(x));
            let t = g.combat.clone().unwrap();
            damage_step(g, t);
            assert_eq!(life(g, B), 16);
        }
        13306 => {
            // Enduring Innocence sees a power-2-or-less entrant. +1 from an anthem
            // distinguishes pre-attachment power 2 from the eventual power 3.
            let watcher = put(g, &named("enduring-innocence", "Enduring Innocence"), BF);
            put(g, &named("glorious-anthem", "Glorious Anthem"), BF);
            let s = put(g, &c.def, BF);
            printed(g, s, true, 0, vec![]);
            let x = tokens(g)[0];
            assert_eq!(g.current_power(x), Some(3));
            pending(g, watcher, 1);
        }
        13323 => {
            let g = &mut GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
            g.turn.active_player = A;
            g.turn.turn_number = 2;
            g.turn.priority_player = Some(A);
            let x = put(g, &named("soul-warden", "Soul Warden"), BF);
            spell(g, c, vec![O(x)]);
            pop(g);
            attack(g, x);
            pop(g);
            let ids = tokens(g);
            assert_eq!(ids.len(), 2);
            // Each Warden must see the other token enter.
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            for id in ids {
                assert_eq!(q.entries.iter().filter(|e| e.source == id).count(), 1);
            }
        }
        13348 => {
            put(g, &probe(Creature, 1), GY);
            spell(g, c, vec![]);
            pop(g);
            let x = g.battlefield[0];
            assert!(g.object_has_ability(x, &StaticAbility::haste()));
            step(g);
            assert_eq!(g.stack.len(), 1);
            g.stack.clear();
            ironsmith::turn::execute_cleanup_step(g);
            g.refresh_continuous_state().unwrap();
            assert!(g.battlefield.contains(&x));
            assert!(!g.object_has_ability(x, &StaticAbility::haste()));
        }
        13350 => {
            // Distinct types in graveyards changes after Tarmogoyf is exiled.
            let x = put(g, &named("tarmogoyf", "Tarmogoyf"), GY);
            put(g, &probe(Land, 1), GY);
            put(g, &probe(Artifact, 1), GY);
            let y = body(g, B);
            let s = put(g, &c.def, Hand);
            fund(g, "1br");
            let a = offer(g, s).unwrap();
            act(
                g,
                A,
                a,
                &mut Pick {
                    select: Some(x),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(g.exile.len(), 1);
            pop(g);
            assert_eq!(g.damage_on(y), 3);
        }
        13368 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            g.move_object_by_effect(x, GY).unwrap();
            step(g);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(life(g, A), 20);
            for no in [true, false] {
                let mut h = g.clone();
                settle(
                    &mut h,
                    &mut Pick {
                        no,
                        ..Default::default()
                    },
                );
                assert_eq!(life(&h, A), if no { 20 } else { 19 });
                assert_eq!(h.battlefield.contains(&s), no);
                assert_eq!(h.player(A).unwrap().hand.len(), usize::from(!no));
            }
        }
        13386 | 13387 => {
            let rust = CounterType::Named("rust".into());
            let s = put(g, &c.def, BF);
            let other = put(g, &c.def, BF);
            let x = g.create_object_from_definition(&probe(Artifact, 2), B, BF);
            let own = add(g, Artifact, 1);
            let y = body(g, A);
            g.add_counters(y, rust.clone(), 2).unwrap();
            printed(g, s, true, 1, vec![P(B)]);
            assert_eq!(g.counter_count(x, rust.clone()), 1);
            assert_eq!(g.counter_count(own, rust.clone()), 0);
            g.add_counters(own, rust.clone(), 1).unwrap();
            printed(g, other, true, 1, vec![P(B)]);
            assert!(!g.battlefield.contains(&x));
            assert!(!g.battlefield.contains(&own));
            g.move_object_by_effect(s, GY).unwrap();
            pending(g, s, 1);
            pop(g);
            assert_eq!(g.counter_count(y, rust), 0);
        }
        13400 => {
            let s = enter(g, &c.def);
            pending(g, s, 1);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(s)]);
            pop(g);
            assert_eq!(g.damage_on(s), 2);
        }
        13402 => {
            let x = body(g, B);
            for _ in 0..2 {
                let s = put(g, &c.def, BF);
                attach(g, s, x);
            }
            assert_eq!(g.current_controller(x), Some(A));
            effect(
                g,
                x,
                A,
                Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B)),
            );
            assert_eq!(life(g, B), 20);
            assert_eq!(g.player(B).unwrap().poison_counters, 2);
        }
        13428 => {
            let s = put(g, &c.def, BF);
            put(g, &probe(Land, 1), Library);
            for i in 0..3 {
                effect(g, s, A, Effect::incubate(4, 1));
                pending(g, s, 0);
                let x = *tokens(g)
                    .iter()
                    .find(|&&x| !g.current_has_card_type(x, Creature))
                    .unwrap();
                effect(g, s, A, Effect::transform(ChooseSpec::SpecificObject(x)));
                assert!(g.current_has_card_type(x, Creature));
                pending(g, s, usize::from(i < 2));
                if i < 2 {
                    settle(
                        g,
                        &mut Pick {
                            no: i == 0,
                            ..Default::default()
                        },
                    );
                }
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(i > 0));
            }
        }
        13472 => {
            put(g, &probe(Instant, 1), GY);
            put(g, &probe(CardType::Sorcery, 2), GY);
            put(g, &probe(Land, 0), GY);
            for _ in 0..4 {
                put(g, &probe(Land, 1), Library);
            }
            spell(g, c, vec![]);
            pop(g);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        }
        13479 => {
            for legal in [false, true] {
                let g = &mut game();
                let x = body(g, A);
                let s = put(g, &named("holy-strength", "Holy Strength"), BF);
                attach(g, s, x);
                let key = g.object(s).unwrap().stable_id;
                spell(g, c, vec![]);
                pop(g);
                effect(g, x, A, Effect::destroy(ChooseSpec::SpecificObject(s)));
                assert_eq!(g.exile.len(), 1);
                g.move_object_by_effect(x, Hand).unwrap();
                if legal {
                    g.create_object_from_definition(
                        &named("gladecover-scout", "Gladecover Scout"),
                        B,
                        BF,
                    );
                }
                step(g);
                pop(g);
                sba(g);
                let id = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(
                    g.object(id).unwrap().zone,
                    if legal { BF } else { Zone::Exile }
                );
            }
        }
        13482 => {
            for (n, no, to) in [(3, false, BF), (3, true, Hand), (4, false, Hand)] {
                let g = &mut game();
                let x = put(g, &probe(Creature, n), GY);
                let key = g.object(x).unwrap().stable_id;
                spell(g, c, vec![O(x)]);
                settle(
                    g,
                    &mut Pick {
                        no,
                        ..Default::default()
                    },
                );
                let id = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(
                    g.object(id).unwrap().zone,
                    to,
                    "mana value {n}, declined {no}"
                );
                assert_eq!(life(g, A), 23);
            }
        }
        _ => unreachable!(),
    }
}
fn walkers(c: &Case) {
    for walker in [true, false] {
        let g = &mut game();
        let s = g.create_object_from_definition(&c.def, B, BF);
        let w = g.create_object_from_definition(
            &CardDefinitionBuilder::new(CardId::new(), "Walker")
                .card_types(vec![CardType::Planeswalker])
                .loyalty(10)
                .build(),
            B,
            BF,
        );
        let mut ds = vec![];
        for _ in 0..if c.id == 13724 { 1 } else { 3 } {
            let x = body(g, A);
            g.remove_summoning_sickness(x);
            ds.push(AttackerDeclaration {
                creature: x,
                target: if walker {
                    AttackTarget::Planeswalker(w)
                } else {
                    AttackTarget::Player(B)
                },
            });
        }
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.mark_combat_phase_started();
        let mut state = CombatState::default();
        let mut q = TriggerQueue::new();
        let res = ironsmith::apply_attacker_declarations(g, &mut state, &mut q, &ds);
        if c.id == 13967 {
            assert_eq!(res.is_ok(), walker);
            continue;
        }
        res.unwrap();
        g.turn.step = Some(Step::DeclareBlockers);
        g.combat = Some(state.clone());
        ironsmith::game_loop::apply_blocker_declarations(g, &mut state, &mut q, &[], B).unwrap();
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        assert_eq!(
            q.entries.iter().filter(|e| e.source == s).count(),
            usize::from(!walker)
        );
    }
}
fn middle(c: &Case) {
    let g = &mut game();
    match c.id {
        13536 => {
            let d = probe(Instant, 2);
            let x = g.create_object_from_definition(&d, B, Zone::Stack);
            g.object_mut(x).unwrap().owner = A;
            g.push_to_stack(StackEntry::new(x, B));
            for z in [Hand, Library, GY] {
                g.create_object_from_definition(&d, B, z);
            }
            spell(g, c, vec![O(x)]);
            pop(g);
            assert_eq!(g.exile.len(), 3);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
            assert!(g.stack.is_empty());
        }
        13546 => {
            for restricted in [false, true] {
                let g = &mut game();
                g.turn.active_player = B;
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
                let d = if restricted {
                    named("savage-beating", "Savage Beating")
                } else {
                    probe(Creature, 3)
                };
                let x = g.create_object_from_definition(
                    &probe(if restricted { Instant } else { Creature }, 1),
                    B,
                    Zone::Stack,
                );
                g.push_to_stack(StackEntry::new(x, B));
                let y = put(g, &d, Hand);
                spell(g, c, vec![O(x)]);
                pop(g);
                assert_eq!(g.stack.len(), usize::from(!restricted));
                assert_eq!(g.player(A).unwrap().hand.contains(&y), restricted);
            }
        }
        13724 | 13967 => walkers(c),
        13741 => {
            for full in [false, true] {
                let g = &mut game();
                for t in [
                    Subtype::Cleric,
                    Subtype::Rogue,
                    Subtype::Wizard,
                    Subtype::Warrior,
                ] {
                    if t == Subtype::Warrior && !full {
                        continue;
                    }
                    let mut d = probe(Creature, 1);
                    d.card.subtypes.push(t);
                    put(g, &d, BF);
                }
                let x = put(g, &probe(Creature, 4), Library);
                let k = g.object(x).unwrap().stable_id;
                spell(g, c, vec![]);
                pop(g);
                let id = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(
                    g.object(id).unwrap().zone,
                    if full { Zone::Stack } else { Hand }
                );
            }
        }
        13750 | 13751 => {
            let x = add(g, Artifact, 1);
            let s = put(g, &c.def, BF);
            let state = |g: &GameState| {
                ironsmith::triggers::check_state_triggers(g, &[])
                    .0
                    .into_iter()
                    .filter(|e| e.source == s)
                    .collect::<Vec<_>>()
            };
            assert!(state(g).is_empty());
            if c.id == 13751 {
                // Goblin Welder exchanges two artifacts simultaneously, so instead use two
                // distinct instructions in one resolving ability.
                g.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![
                        Effect::destroy(ChooseSpec::SpecificObject(x)),
                        Effect::create_tokens(probe(Artifact, 1), 1),
                    ],
                ));
                pop(g);
                assert_eq!(tokens(g).len(), 1);
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(g, &mut q).unwrap();
                for e in state(g) {
                    q.add(e)
                }
                q.entries.retain(|e| e.source == s);
                assert_eq!(q.entries.len(), 1);
                stack(g, q);
            } else {
                g.move_object_by_effect(x, GY).unwrap();
                let mut q = TriggerQueue::new();
                for e in state(g) {
                    q.add(e)
                }
                assert_eq!(q.entries.len(), 1);
                stack(g, q);
                add(g, Artifact, 1);
            }
            pop(g);
            assert!(!g.battlefield.contains(&s));
        }
        13763 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            let y = body(g, A);
            g.tap(x);
            g.tap(y);
            attach(g, s, x);
            fund(g, "2u");
            activate(g, s, vec![]);
            for left in [false, true] {
                let mut h = g.clone();
                attach(&mut h, s, y);
                if left {
                    h.move_object_by_effect(s, GY).unwrap();
                }
                pop(&mut h);
                assert!(h.is_tapped(x));
                assert!(!h.is_tapped(y));
            }
        }
        13789 | 13790 | 13791 => {
            let s = put(g, &c.def, BF);
            let p = g.current_power(s).unwrap();
            if c.id == 13791 {
                let id = put(g, &named("street-wraith", "Street Wraith"), Hand);
                put(g, &probe(Land, 1), Library);
                activate(g, id, vec![]);
                assert_eq!(life(g, A), 18);
                assert_eq!(g.stack.len(), 1);
                pop(g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            if c.id == 13790 {
                let id = put(g, &named("sol-ring", "Sol Ring"), BF);
                let a = compute_legal_actions(g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==id))
                    .unwrap();
                act(g, A, a, &mut First).unwrap();
                assert!(g.stack.is_empty());
                assert!(g.is_tapped(id));
            }
            let x = put(g, &named("shuko", "Shuko"), BF);
            let y = body(g, A);
            for i in 1..=3 {
                activate(g, x, vec![O(y)]);
                assert_eq!(g.stack.len(), 2);
                pop(g);
                assert_eq!(g.current_power(s), Some(p + i));
                pop(g);
            }
        }
        13799 => {
            let mut d = probe(Creature, 2);
            d.abilities
                .push(Ability::static_ability(StaticAbility::trample()));
            let x = put(g, &d, BF);
            g.add_counters(x, PLUS, 5).unwrap();
            let y = body(g, B);
            effect(
                g,
                x,
                A,
                Effect::deal_damage(1, ChooseSpec::SpecificObject(y)),
            );
            let s = put(g, &c.def, BF);
            attach(g, s, y);
            let q = damage_step(g, blocked(x, y));
            assert_eq!(g.damage_on(y), 5);
            assert_eq!(life(g, B), 17);
            assert!(q.entries.iter().any(|e| e.source == s));
        }
        13807 => {
            let x = body(g, B);
            let y = body(g, B);
            let z = body(g, B);
            for id in [x, y] {
                g.add_counters(id, PLUS, 1).unwrap();
            }
            for id in [x, y] {
                let mut h = g.clone();
                spell(&mut h, c, vec![]);
                let mut dm = Pick {
                    select: Some(id),
                    ..Default::default()
                };
                settle(&mut h, &mut dm);
                assert_eq!(dm.chooser, Some(B));
                for t in [x, y, z] {
                    assert_eq!(h.battlefield.contains(&t), id != t);
                }
            }
        }
        13828 | 13829 => {
            let s = put(g, &c.def, BF);
            let mut d = probe(Creature, 1);
            d.abilities
                .push(Ability::static_ability(StaticAbility::lifelink()));
            let x = put(g, &d, BF);
            let y = put(g, &d, BF);
            let mut t = combat(x);
            t.attackers.push(AttackerInfo {
                creature: y,
                target: AttackTarget::Player(B),
            });
            let mut q = damage_step(g, t);
            q.entries.retain(|e| e.source == s);
            assert_eq!(q.entries.len(), 2);
            assert_eq!(life(g, A), 24);
            put_triggers_on_stack_with_dm(
                g,
                &mut q,
                &mut Pick {
                    target: vec![O(x)],
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(g.stack.iter().all(|e| e.targets == vec![O(x)]));
            fund(g, "1w");
            settle(
                g,
                &mut Pick {
                    no: true,
                    ..Default::default()
                },
            );
            assert_eq!(g.counter_count(x, PLUS), 0);
            pop(g);
            assert_eq!(g.counter_count(x, PLUS), 2);
        }
        13831 => {
            let x = body(g, B);
            let s = enter(g, &c.def);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            q.entries.retain(|e| e.source == s);
            put_triggers_on_stack_with_dm(
                g,
                &mut q,
                &mut Pick {
                    target: vec![O(x)],
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
            let mut h = g.clone();
            pop(&mut h);
            assert_eq!(h.damage_on(x), 4);
            assert_eq!(tokens(&h).len(), 1);
            g.move_object_by_effect(x, Hand).unwrap();
            pop(g);
            assert!(tokens(g).is_empty());
        }
        _ => unreachable!(),
    }
}
fn cutpurse(c: &Case) {
    let g = &mut three();
    let s = put(g, &c.def, BF);
    printed(g, s, true, 0, vec![]);
    let x = body(g, B);
    match c.id {
        13834 => {
            // Hero of Bladehold would create tapped, attacking Soldiers.
            let h = g.create_object_from_definition(
                &named("hero-of-bladehold", "Hero of Bladehold"),
                B,
                BF,
            );
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            g.remove_summoning_sickness(h);
            let mut t = CombatState::default();
            let mut q = TriggerQueue::new();
            ironsmith::apply_attacker_declarations(
                g,
                &mut t,
                &mut q,
                &[AttackerDeclaration {
                    creature: h,
                    target: AttackTarget::Player(A),
                }],
            )
            .unwrap();
            g.combat = Some(t);
            stack(g, q);
            assert_eq!(g.stack.len(), 2);
            pop(g);
            pop(g);
            assert_eq!(tokens(g).len(), 2);
            for id in tokens(g) {
                assert!(g.is_tapped(id));
                assert_eq!(g.current_controller(id), Some(A));
            }
            assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 1);
        }
        13835 => {
            // The similarly named helper actually exiles at end of combat.
            let k = g.create_object_from_definition(
                &named("kiki-jiki-mirror-breaker", "Kiki-Jiki, Mirror Breaker"),
                B,
                BF,
            );
            let mut e = entry(g, k, false, 0, vec![O(x)]);
            e.controller = B;
            g.push_to_stack(e);
            pop(g);
            let id = tokens(g)[0];
            assert_eq!(g.current_controller(id), Some(A));
            step(g);
            assert_eq!(g.stack.last().unwrap().controller, B);
            pop(g);
            assert!(g.battlefield.contains(&id));
        }
        13836 => {
            let y = g.create_object_from_definition(&c.def, C, BF);
            let mut e = entry(g, y, true, 0, vec![]);
            e.controller = C;
            g.push_to_stack(e);
            pop(g);
            let mut winners = vec![];
            for last in [false, true] {
                let mut h = g.clone();
                h.push_to_stack(StackEntry::ability(
                    x,
                    B,
                    vec![Effect::create_tokens(probe(Creature, 1), 1)],
                ));
                settle(
                    &mut h,
                    &mut Pick {
                        last,
                        ..Default::default()
                    },
                );
                assert_eq!(tokens(&h).len(), 1);
                winners.push(h.current_controller(tokens(&h)[0]).unwrap());
            }
            assert!(winners.contains(&A) && winners.contains(&C));
        }
        13837 => {
            let j = g.create_object_from_definition(
                &named("jace-cunning-castaway", "Jace, Cunning Castaway"),
                B,
                BF,
            );
            let mut e = entry(g, j, false, 1, vec![]);
            e.controller = B;
            g.push_to_stack(e);
            pop(g);
            let id = tokens(g)[0];
            assert_eq!(g.current_controller(id), Some(A));
            fund(g, "g");
            let t = put(g, &named("giant-growth", "Giant Growth"), Hand);
            let a = offer(g, t).unwrap();
            act(
                g,
                A,
                a,
                &mut Pick {
                    target: vec![O(id)],
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack.last().unwrap().controller, A);
            assert_eq!(g.stack.last().unwrap().object_id, id);
            pop(g);
            assert!(!g.battlefield.contains(&id));
        }
        _ => unreachable!(),
    }
}
fn resolve_choices(c: &Case) {
    let g = &mut game();
    match c.id {
        13855 => {
            let s = enter(g, &c.def);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            q.entries.retain(|e| e.source == s);
            put_triggers_on_stack_with_dm(
                g,
                &mut q,
                &mut Pick {
                    target: vec![P(B)],
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(g.stack.last().unwrap().targets, vec![P(B)]);
            for ty in [Creature, Land] {
                let mut h = g.clone();
                put(&mut h, &probe(ty, 2), Hand);
                pop(&mut h);
                assert_eq!(life(&h, B), if ty == Creature { 18 } else { 20 });
                assert!(h.player(A).unwrap().hand.is_empty());
            }
        }
        13868 | 13870 => {
            let s = put(g, &c.def, BF);
            let x = body(g, B);
            let double = c.id == 13870;
            if double {
                put(g, &named("doubling-season", "Doubling Season"), BF);
            } else {
                g.add_counters(s, CounterType::Quest, 1).unwrap();
            }
            printed(g, s, true, 0, vec![]);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            put_triggers_on_stack_with_dm(
                g,
                &mut q,
                &mut Pick {
                    target: vec![O(x)],
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(
                g.counter_count(s, CounterType::Quest),
                if double { 4 } else { 3 }
            );
            assert_eq!(g.stack.len(), if double { 2 } else { 1 });
            if !double {
                g.move_object_by_effect(s, GY).unwrap();
                settle(
                    g,
                    &mut Pick {
                        no: true,
                        ..Default::default()
                    },
                );
                assert_eq!(g.damage_on(x), 3);
            }
        }
        13890 | 13894 => {
            for d in &c.faces {
                g.register_linked_face_definition(d);
            }
            let s = put(g, c.faces.last().unwrap(), BF);
            g.mark_room_fully_unlocked(s);
            g.refresh_continuous_state().unwrap();
            let x = put(g, &probe(Creature, 4), Hand);
            let y = put(g, &named("village-rites", "Village Rites"), Hand);
            assert!(offer(g, y).is_none());
            let t = body(g, A);
            assert!(offer(g, y).is_some());
            let mut h = g.clone();
            h.turn.phase = Phase::Combat;
            h.turn.step = Some(Step::DeclareAttackers);
            assert!(offer(&h, x).is_none());
            assert!(offer(&h, y).is_some());
            let cast = if c.id == 13890 { y } else { x };
            let a = offer(g, cast).unwrap();
            act(g, A, a, &mut First).unwrap();
            assert_eq!(life(g, A), if cast == x { 16 } else { 19 });
            assert_eq!(g.battlefield.contains(&t), cast == x);
            pop(g);
            g.turn.priority_player = Some(A);
            let z = put(g, &probe(Creature, 2), Hand);
            assert!(offer(g, z).is_none());
        }
        13907 => {
            let x = body(g, A);
            let y = body(g, A);
            g.tap(y);
            attack(g, x);
            spell(g, c, vec![]);
            pop(g);
            assert_eq!(tokens(g).len(), 2);
            assert!(tokens(g).iter().all(|&x| g.is_tapped(x)));
            assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 1);
        }
        13909 => {
            for tapped in [false, true] {
                let g = &mut game();
                let s = put(g, &c.def, BF);
                let x = body(g, B);
                if tapped {
                    g.tap(x);
                }
                attack(g, s);
                settle(
                    g,
                    &mut Pick {
                        no: true,
                        ..Default::default()
                    },
                );
                assert_eq!(g.must_block_attacker(x, s), !tapped);
            }
        }
        13956 => {
            let s = put(g, &c.def, BF);
            let z = put(g, &named("branching-evolution", "Branching Evolution"), BF);
            let x = body(g, A);
            effect(
                g,
                z,
                A,
                Effect::put_counters(PLUS, 1, ChooseSpec::SpecificObject(x)),
            );
            assert_eq!(g.counter_count(x, PLUS), 2);
            fund(g, "4");
            activate(g, s, vec![]);
            pop(g);
            assert!(g.current_has_card_type(s, Creature));
            assert_eq!(g.counter_count(s, PLUS), 2);
        }
        13965 => {
            for all in [false, true] {
                let g = &mut game();
                let s = put(g, &c.def, BF);
                let x = body(g, A);
                let f = if all {
                    ObjectFilter::permanent()
                } else {
                    ObjectFilter::creature()
                };
                effect(g, x, A, Effect::destroy_all(f));
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.battlefield.contains(&s), !all);
                pending(g, s, usize::from(!all));
                if !all {
                    pop(g);
                    assert_eq!(tokens(g).len(), 1);
                }
            }
        }
        _ => unreachable!(),
    }
}
fn later(c: &Case) {
    let g = &mut game();
    match c.id {
        13971..=13973 => {
            let s = put(g, &c.def, BF);
            for i in 0..6 {
                put(g, &probe(Land, i), Library);
            }
            let before = g.player(A).unwrap().library.clone();
            let p = match c.id {
                13971 => 0,
                13972 => 1,
                _ => 2,
            };
            let d = CardDefinitionBuilder::new(CardId::new(), "Seed")
                .card_types(vec![Creature])
                .power_toughness(PowerToughness::fixed(p, 2))
                .build();
            let x = enter(g, &d);
            pending(g, s, 1);
            if c.id == 13973 {
                g.add_counters(x, PLUS, 2).unwrap();
            }
            for gone in [false, true] {
                let mut h = g.clone();
                if gone {
                    h.move_object_by_effect(x, GY).unwrap();
                }
                let mut dm = Pick::default();
                settle(&mut h, &mut dm);
                assert_eq!(dm.look, if p == 2 { 4 } else { p as usize });
                if p <= 1 {
                    assert_eq!(h.player(A).unwrap().library, before);
                }
            }
        }
        13986 | 13989 => {
            let s = put(g, &c.def, BF);
            for other in [Creature, Enchantment] {
                let mut h = g.clone();
                let mut d = probe(other, 2);
                let a = if c.id == 13986 {
                    super::subject(&serde_json::json!({"route":"skin-invasion-skin-shedder","faces":["Skin Invasion","Skin Shedder"]})).remove(0)
                } else {
                    let mut a = probe(Enchantment, 3);
                    a.card.supertypes.push(ironsmith::Supertype::Legendary);
                    d.card.supertypes.push(ironsmith::Supertype::Legendary);
                    a
                };
                put(&mut h, &a, Hand);
                h.create_object_from_definition(&d, B, Hand);
                printed(&mut h, s, true, 0, vec![]);
                assert_eq!(life(&h, B), if other == Enchantment { 17 } else { 20 });
                assert_eq!(h.player(B).unwrap().graveyard.len(), 1);
            }
        }
        13992 => {
            for ty in [
                Creature,
                Land,
                Enchantment,
                Artifact,
                CardType::Planeswalker,
                CardType::Battle,
                Instant,
                CardType::Sorcery,
            ] {
                put(g, &probe(ty, 2), GY);
            }
            spell(g, c, vec![]);
            pop(g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert!(g.object_has_card_type(g.player(A).unwrap().hand[0], Creature));
        }
        14001 => {
            let s = put(g, &c.def, BF);
            let start = g.current_power(s).unwrap();
            fund(g, "2rg");
            activate(g, s, vec![]);
            pop(g);
            assert_eq!(g.current_power(s), Some(start + 1));
        }
        14003 | 14004 => {
            let x = put(g, &c.def, BF);
            let d = CardDefinitionBuilder::new(CardId::new(), "Blocker")
                .card_types(vec![Creature])
                .power_toughness(PowerToughness::fixed(1, if c.id == 14003 { 1 } else { 4 }))
                .build();
            let y = g.create_object_from_definition(&d, B, BF);
            let mut q = damage_step(g, blocked(x, y));
            q.entries.retain(|e| e.source == x);
            assert_eq!(q.entries.len(), 1);
            sba(g);
            assert_eq!(g.battlefield.contains(&y), c.id == 14004);
            stack(g, q);
            assert_eq!(g.turn_store.turn_history.completed_coin_flip_count(A), 0);
            pop(g);
            assert_eq!(g.turn_store.turn_history.completed_coin_flip_count(A), 1);
        }
        14006 => {
            let s = put(g, &c.def, Hand);
            fund(g, "b");
            assert!(offer(g, s).is_none());
            let x = g.create_object_from_definition(&probe(Land, 0), B, GY);
            let a = offer(g, s).unwrap();
            act(g, A, a, &mut First).unwrap();
            assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
        }
        14026 => {
            let x = put(g, &c.def, GY);
            let s = put(g, &named("tarmogoyf", "Tarmogoyf"), BF);
            assert!(g.object_has_card_type(x, CardType::Kindred));
            assert_eq!(g.current_power(s), Some(2));
            put(g, &probe(Instant, 2), GY);
            assert_eq!(g.current_power(s), Some(2));
        }
        14103 => {
            use ironsmith_core::CoinFace::{Heads, Tails};
            let s = put(g, &c.def, BF);
            let x = body(g, B);
            let y = body(g, A);
            let z = body(g, B);
            fund(g, "73");
            activate(g, s, vec![O(x), O(y)]);
            g.force_next_coin_flip(Tails);
            g.force_next_coin_flip(Tails);
            g.force_next_coin_flip(Heads);
            settle(
                g,
                &mut Pick {
                    target: vec![O(z), O(y)],
                    ..Default::default()
                },
            );
            assert_eq!(g.turn_store.turn_history.completed_coin_flip_count(A), 3);
            assert!(g.battlefield.contains(&y) && g.battlefield.contains(&z));
            assert!(!g.battlefield.contains(&x));
        }
        14115 | 14116 => {
            let s = enter(g, &c.def);
            assert_eq!(g.counter_count(s, PLUS), 4);
            let x = body(g, A);
            let y = body(g, A);
            if c.id == 14115 {
                put(g, &named("glorious-anthem", "Glorious Anthem"), BF);
                g.remove_counters(s, PLUS, 4, None, None).unwrap();
            }
            g.push_to_stack(entry(g, s, true, 0, vec![]));
            settle(
                g,
                &mut Pick {
                    no: c.id == 14115,
                    select: (c.id == 14116).then_some(x),
                    ..Default::default()
                },
            );
            sba(g);
            assert!(g.battlefield.contains(&s) && g.battlefield.contains(&y));
            assert_eq!(g.battlefield.contains(&x), c.id == 14115);
            assert_eq!(g.counter_count(s, PLUS), if c.id == 14115 { 0 } else { 5 });
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "earlier" => earlier(c),
        "middle" => middle(c),
        "cutpurse" => cutpurse(c),
        "choices" => resolve_choices(c),
        "later" => later(c),
        _ => unreachable!(),
    }
}
