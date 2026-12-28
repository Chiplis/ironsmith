//! Defender of Law through Desert Warfare.
use super::myriad::{act, fund};
use super::*;
use CardType::{Artifact, Creature, Instant, Land};
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo, ChooseSpec, CombatState,
    DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, ObjectKind, StackEntry,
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
    seats: Vec<(PlayerId, usize)>,
    modes: Vec<usize>,
    amount: u32,
    optional: bool,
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
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        self.amount.clamp(c.min, c.max)
    }
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        "Opt".into()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.description.starts_with("Choose how to pay pip ") {
            let pool = &g.player(c.player).unwrap().mana_pool;
            if let Some(option) = c.options.iter().find(|option| option.legal &&
                ((pool.green > 0 && option.description.starts_with("{G}"))
                    || (pool.black > 0 && option.description.starts_with("{B}"))))
            {
                return vec![option.index];
            }
        }
        if !self.modes.is_empty() && c.description.to_lowercase().contains("choose mode") {
            return self.modes.clone();
        }
        let choices: Vec<_> = c.options.iter().filter(|o| o.legal).collect();
        if self.no && c.min == 0 {
            return vec![];
        }
        if let Some(o) = choices.iter().find(|o| {
            o.description == "Confirm payment"
                || (c.description == "Choose what to copy as this permanent enters"
                    && o.object_id.is_some())
        }) {
            return vec![o.index];
        }
        if let Some(o) = choices
            .iter()
            .find(|o| o.description.eq_ignore_ascii_case("creature"))
        {
            return vec![o.index];
        }
        if self.last && c.max == 1 && !choices.is_empty() {
            return vec![choices.last().unwrap().index];
        }
        if self.optional && c.min == 0 && !choices.is_empty() {
            return vec![choices[0].index];
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.chooser = Some(c.player);
        self.seats.push((c.player, g.exile.len()));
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
use ironsmith::{
    PlayerFilter, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
};
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn sub(g: &mut GameState, t: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    put(g, &d, BF)
}
fn play(g: &mut GameState, x: ObjectId, dm: &mut Pick) {
    g.turn.priority_player = Some(A);
    let a = offer(g, x).expect("spell available");
    act(g, A, a, dm).unwrap();
}
fn stage(g: &mut GameState, step: Step) {
    g.turn.phase = match step {
        Step::Upkeep => Phase::Beginning,
        _ => Phase::Combat,
    };
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    stack(g, q);
}
fn die(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn stock(g: &mut GameState, p: PlayerId, n: usize) {
    for i in 1..=n {
        g.create_object_from_definition(&probe(Land, i as u32), p, Library);
    }
}
fn block(g: &mut GameState, x: ObjectId, y: Option<ObjectId>) -> TriggerQueue {
    attack(g, x);
    g.turn.step = Some(Step::DeclareBlockers);
    let mut t = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    let ds = y
        .into_iter()
        .map(|blocker| ironsmith::decision::BlockerDeclaration {
            blocker,
            blocking: x,
        })
        .collect::<Vec<_>>();
    ironsmith::apply_blocker_declarations(g, &mut t, &mut q, &ds, B).unwrap();
    g.combat = Some(t);
    q
}
const M: CounterType = CounterType::MinusOneMinusOne;
fn striker(p: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Striker")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(p, 5))
        .build()
}
fn hit(g: &mut GameState, x: ObjectId, p: PlayerId, n: i32) {
    let controller = g.current_controller(x).unwrap();
    effect(
        g,
        x,
        controller,
        Effect::deal_damage(n, ChooseSpec::SpecificPlayer(p)),
    );
}
fn defend(c: &Case) {
    let g = &mut game();
    match c.id {
        16200 => {
            g.turn.active_player = B;
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            let x = put(g, &c.def, Hand);
            fund(g, "2w");
            play(g, x, &mut Pick::default());
            let id = g.stack.last().unwrap().object_id;
            assert!(g.current_has_card_type(id, Creature));
            assert!(!g.current_has_card_type(id, Instant));
        }
        16202 => {
            let x = put(g, &c.def, Hand);
            let k = g.object(x).unwrap().stable_id;
            fund(g, "4w");
            play(
                g,
                x,
                &mut Pick {
                    amount: 2,
                    ..Default::default()
                },
            );
            pop(g);
            let s = g.find_object_by_stable_id(k).unwrap();
            pending(g, s, 1);
            fund(g, "5w");
            let a = ready(g, s).unwrap();
            act(
                g,
                A,
                a,
                &mut Pick {
                    amount: 3,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(g.stack.len(), 2);
            pop(g);
            assert_eq!(tokens(g).len(), 3);
            pop(g);
            assert_eq!(tokens(g).len(), 5);
        }
        16219 => {
            let x = put(g, &striker(8), BF);
            change(g, x, Modification::AddAbility(StaticAbility::trample()));
            let y = body(g, B);
            let t = blocked(x, y);
            let assign =
                |g: &GameState| ironsmith::combat_state::combat_damage_assignment_player(g, &t, x);
            assert_eq!(assign(g), Some(A));
            g.create_object_from_definition(&c.def, B, BF);
            g.refresh_continuous_state().unwrap();
            assert_eq!(assign(g), Some(B));
        }
        16223 => {
            let s = put(g, &c.def, Library);
            assert!(
                g.current_has_subtype(s, Subtype::Bird) && g.current_has_subtype(s, Subtype::Rebel)
            );
            let y = put(g, &c.def, BF);
            g.remove_summoning_sickness(y);
            fund(g, "4");
            activate(g, y, vec![]);
            pop(g);
            assert_eq!(g.battlefield.len(), 2);
            assert!(
                g.battlefield
                    .iter()
                    .all(|&id| g.current_has_subtype(id, Subtype::Bird))
            );
        }
        16226 => {
            let x = body(g, A);
            g.add_counters(x, M, 1).unwrap();
            let s = put(g, &c.def, BF);
            effect(
                g,
                s,
                A,
                Effect::put_counters(M, 5, ChooseSpec::SpecificObject(s)),
            );
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas(g, &mut q).unwrap();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            assert!(!g.battlefield.contains(&s));
            q.entries.retain(|e| e.source == s);
            assert_eq!(q.entries.len(), 1);
            stack(g, q);
            pop(g);
            assert_eq!(g.counter_count(x, M), 0);
        }
        16281 | 16282 => {
            let z = body(g, B);
            let id = put(g, &c.def, Hand);
            fund(g, "rw");
            play(g, id, &mut Pick::default());
            assert!(g.stack.last().unwrap().targets.is_empty());
            let x = body(g, B);
            settle(
                g,
                &mut Pick {
                    select: Some(x),
                    target: vec![O(x)],
                    ..Default::default()
                },
            );
            hit(g, z, A, 1);
            assert_eq!(life(g, A), 19);
            if c.id == 16281 {
                hit(g, x, A, 3);
                assert_eq!((life(g, A), life(g, B)), (19, 17));
                hit(g, x, A, 2);
                assert_eq!(life(g, A), 17);
            } else {
                let shield = put(g, &named("healing-salve", "Healing Salve"), Zone::Stack);
                g.push_to_stack(
                    StackEntry::new(shield, A)
                        .with_chosen_modes(Some(vec![1]))
                        .with_targets(vec![P(A)]),
                );
                pop(g);
                let mut losses = vec![];
                for last in [false, true] {
                    let mut h = g.clone();
                    h.push_to_stack(StackEntry::ability(
                        x,
                        B,
                        vec![Effect::deal_damage(5, ChooseSpec::SpecificPlayer(A))],
                    ));
                    settle(
                        &mut h,
                        &mut Pick {
                            last,
                            ..Default::default()
                        },
                    );
                    assert_eq!(life(&h, A), 19);
                    losses.push(20 - life(&h, B));
                }
                losses.sort();
                assert_eq!(losses, [2, 5]);
            }
        }
        16306 => {
            let spellcard = probe(Creature, 3);
            for angel in [false, true] {
                let g = &mut game();
                let x = put(g, &spellcard, GY);
                let k = g.object(x).unwrap().stable_id;
                if angel {
                    let s = put(g, &named("xenograft", "Xenograft"), BF);
                    g.set_chosen_creature_type(s, Subtype::Angel);
                }
                assert!(!g.current_has_subtype(x, Subtype::Angel));
                spell(g, c, vec![O(x)]);
                pop(g);
                let id = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_has_subtype(id, Subtype::Angel), angel);
                assert_eq!(g.counter_count(id, PLUS), if angel { 2 } else { 0 });
            }
        }
        16314 => {
            for n in 0..=2 {
                let g = &mut game();
                put(g, &c.def, BF);
                if n >= 1 {
                    put(g, &named("diregraf-ghoul", "Diregraf Ghoul"), BF);
                }
                if n == 2 {
                    put(g, &named("raging-goblin", "Raging Goblin"), BF);
                }
                stage(g, Step::Upkeep);
                assert_eq!(g.stack.len(), usize::from(n != 0));
                if n > 0 {
                    pop(g);
                }
                assert_eq!(life(g, A), 20 + 2 * n);
            }
        }
        16323..=16325 => {
            let s = g.create_object_from_definition(&c.def, B, BF);
            g.set_chosen_subtype(s, Subtype::Jace);
            let w = g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Jace")
                    .card_types(vec![CardType::Planeswalker])
                    .subtypes(vec![Subtype::Jace])
                    .loyalty(2)
                    .build(),
                B,
                BF,
            );
            if g.counter_count(w, CounterType::Loyalty) == 0 {
                g.add_counters(w, CounterType::Loyalty, 2).unwrap();
            }
            let x = put(g, &striker(3), BF);
            let y = put(g, &striker(6), BF);
            let guard = body(g, B);
            change(g, x, Modification::AddAbility(StaticAbility::lifelink()));
            assert!(g.object_has_ability(w, &StaticAbility::hexproof()));
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            for id in [x, y] {
                g.remove_summoning_sickness(id);
            }
            let mut t = CombatState::default();
            let mut q = TriggerQueue::new();
            ironsmith::apply_attacker_declarations(
                g,
                &mut t,
                &mut q,
                &[
                    AttackerDeclaration {
                        creature: x,
                        target: AttackTarget::Planeswalker(w),
                    },
                    AttackerDeclaration {
                        creature: y,
                        target: AttackTarget::Player(B),
                    },
                ],
            )
            .unwrap();
            g.turn.step = Some(Step::DeclareBlockers);
            ironsmith::apply_blocker_declarations(
                g,
                &mut t,
                &mut q,
                &[ironsmith::decision::BlockerDeclaration {
                    blocker: guard,
                    blocking: y,
                }],
                B,
            )
            .unwrap();
            damage_step(g, t);
            assert_eq!(life(g, A), 23);
            assert_eq!(g.counter_count(w, CounterType::Loyalty), 1);
            sba(g);
            assert!(!g.battlefield.contains(&guard));
            assert!(g.battlefield.contains(&w));
        }
        16328 => {
            let x = enter(g, &c.def);
            assert_eq!(g.counter_count(x, M), 2);
            for (n, payment) in [(1, "b"), (0, "g")] {
                fund(g, payment);
                activate(g, x, vec![]);
                assert_eq!(
                    g.stack.len(),
                    1,
                    "activation with {payment} should be on the stack"
                );
                assert_eq!(g.counter_count(x, M), n);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                pop(g);
            }
            effect(g, x, A, Effect::destroy(ChooseSpec::SpecificObject(x)));
            assert!(g.is_tapped(x) && g.battlefield.contains(&x));
        }
        _ => unreachable!(),
    }
}
fn del(c: &Case) {
    let g = &mut game();
    match c.id {
        16351 | 16354 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            fund(g, "2");
            activate(g, s, vec![O(x)]);
            assert_eq!(
                g.stack.last().unwrap().targets,
                vec![O(x)],
                "the creature must be targeted upon activation"
            );
            pop(g);
            assert_eq!(life(g, A), 20);
            assert_eq!(g.counter_count(s, CounterType::Cube), 0);
            let mut h = g.clone();
            let y = body(&mut h, B);
            assert!(block(&mut h, x, Some(y)).entries.is_empty());
            let q = block(g, x, None);
            assert_eq!(q.entries.len(), 1);
            stack(g, q);
            pop(g);
            if c.id == 16351 {
                assert_eq!(life(g, A), 22);
            } else {
                assert_eq!(g.counter_count(s, CounterType::Cube), 1);
            }
            let t = g.combat.clone().unwrap();
            damage_step(g, t);
            assert_eq!(life(g, B), 20);
        }
        16360 | 16362 => {
            let g = &mut three();
            let s = put(g, &c.def, BF);
            let witness = put(g, &named("goblin-rabblemaster", "Goblin Rabblemaster"), BF);
            g.remove_summoning_sickness(s);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut q = TriggerQueue::new();
            let mut t = CombatState::default();
            ironsmith::apply_attacker_declarations(
                g,
                &mut t,
                &mut q,
                &[AttackerDeclaration {
                    creature: s,
                    target: AttackTarget::Player(B),
                }],
            )
            .unwrap();
            g.combat = Some(t);
            put_triggers_on_stack_with_dm(
                g,
                &mut q,
                &mut Pick {
                    target: vec![O(witness)],
                    ..Default::default()
                },
            )
            .unwrap();
            g.force_next_die_roll(1);
            settle(
                g,
                &mut Pick {
                    last: true,
                    ..Default::default()
                },
            );
            let id = tokens(g)[0];
            assert_eq!(g.current_name(id), g.current_name(witness));
            assert!(g.is_tapped(id));
            let target = g
                .combat
                .as_ref()
                .unwrap()
                .attackers
                .iter()
                .find(|a| a.creature == id)
                .unwrap()
                .target
                .clone();
            if c.id == 16362 {
                assert_eq!(target, AttackTarget::Player(C));
            }
            pending(g, id, 0);
        }
        16363 => {
            g.turn.active_player = B;
            let x = body(g, B);
            g.tap(x);
            let s = put(g, &c.def, Hand);
            fund(g, "1br");
            play(
                g,
                s,
                &mut Pick {
                    target: vec![O(x)],
                    ..Default::default()
                },
            );
            pop(g);
            assert!(g.is_tapped(x));
            assert_eq!(life(g, B), 18);
        }
        16371 => {
            let donor = put(g, &probe(Creature, 7), BF);
            let copy = put(g, &named("clone", "Clone"), Hand);
            let key = g.object(copy).unwrap().stable_id;
            assert!(
                !g.move_object_with_etb_processing_with_dm(
                    copy,
                    BF,
                    &mut Pick {
                        select: Some(donor),
                        ..Default::default()
                    }
                )
                .unwrap()
                .pending
            );
            let id = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.current_name(id), g.current_name(donor));
            spell(g, c, vec![O(id)]);
            pop(g);
            assert_eq!(tokens(g).len(), 7);
            assert_eq!(g.current_name(g.exile[0]).unwrap(), "Clone");
        }
        16382 => {
            for (before, after) in [(false, true), (true, false), (true, true)] {
                let g = &mut game();
                let s = put(g, &c.def, BF);
                let x = body(g, A);
                if before {
                    g.add_counters(x, PLUS, 1).unwrap();
                }
                attack(g, s);
                assert_eq!(g.stack.len(), usize::from(before));
                if !after {
                    die(g, x);
                }
                if !before {
                    g.add_counters(x, PLUS, 1).unwrap();
                }
                if before {
                    pop(g);
                }
                assert_eq!(life(g, B), if before && after { 19 } else { 20 });
            }
        }
        _ => unreachable!(),
    }
}
fn demon(c: &Case) {
    let g = &mut game();
    match c.id {
        16439 => {
            for leaving in [A, B] {
                let g = &mut three();
                let s = put(g, &c.def, BF);
                let x = g.create_object_from_definition(&probe(Creature, 2), B, GY);
                let k = g.object(x).unwrap().stable_id;
                g.player_mut(A).unwrap().energy_counters = 4;
                fund(g, "2b");
                activate(g, s, vec![O(x)]);
                pop(g);
                let id = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_controller(id), Some(A));
                assert!(g.is_tapped(id));
                g.leave_game(leaving).unwrap();
                assert!(!g.battlefield.contains(&id));
                let now = g.find_object_by_stable_id(k);
                if leaving == A {
                    assert!(g.exile.contains(&now.unwrap()));
                } else {
                    assert!(now.is_none());
                }
            }
        }
        16453 => {
            let s = put(g, &c.def, BF);
            let x = put(g, &named("fear-of-exposure", "Fear of Exposure"), Hand);
            assert!(offer(g, x).is_none());
            let y = body(g, A);
            play(g, x, &mut Pick::default());
            assert!(g.is_tapped(y) && g.is_tapped(s));
            let card = g.stack.last().unwrap().object_id;
            let mv = ironsmith::UnifiedObjectSnapshot::from_object(g.object(card).unwrap(), g)
                .mana_value();
            assert_eq!(life(g, A), 20 - mv as i32);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        16454 => {
            put(g, &c.def, BF);
            let x = put(g, &named("mana-bloom", "Mana Bloom"), Hand);
            let k = g.object(x).unwrap().stable_id;
            play(
                g,
                x,
                &mut Pick {
                    amount: 4,
                    ..Default::default()
                },
            );
            assert_eq!(g.stack.last().unwrap().x_value.unwrap_or_default(), 0);
            assert_eq!(life(g, A), 19);
            pop(g);
            assert_eq!(
                g.counter_count(g.find_object_by_stable_id(k).unwrap(), CounterType::Charge),
                0
            );
        }
        16455 | 16456 => {
            let s = put(g, &c.def, BF);
            let x = creature(g, "Leader", 3, 1);
            if c.id == 16456 {
                g.set_as_commander(x, A);
            }
            let y = body(g, B);
            let z = body(g, B);
            let mut t = blocked(x, y);
            t.attackers.push(AttackerInfo {
                creature: s,
                target: AttackTarget::Player(B),
            });
            if c.id == 16455 {
                g.add_counters(x, PLUS, 2).unwrap();
            }
            g.refresh_continuous_state().unwrap();
            let mut q = damage_step(g, t);
            q.entries.retain(|e| e.source == s);
            assert_eq!(q.entries.len(), 1);
            sba(g);
            if c.id == 16455 {
                assert!(!g.battlefield.contains(&y));
            } else {
                assert!(!g.battlefield.contains(&x));
            }
            stack(g, q);
            settle(
                g,
                &mut Pick {
                    select: Some(z),
                    ..Default::default()
                },
            );
            assert!(!g.battlefield.contains(&z));
        }
        16463 => {
            let s = enter(g, &c.def);
            pending(g, s, 1);
            pop(g);
            assert!(!g.battlefield.contains(&s));
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        16468 | 16684 | 16685 => {
            for p in [A, B] {
                let g = &mut game();
                g.turn.active_player = p;
                g.turn.priority_player = Some(p);
                let s = put(g, &c.def, BF);
                let x = g.create_object_from_definition(
                    &named("diregraf-ghoul", "Diregraf Ghoul"),
                    p,
                    Hand,
                );
                g.player_mut(p).unwrap().mana_pool.add(ManaSymbol::Black, 1);
                let a = compute_legal_actions(g, p)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
                    .unwrap();
                act(g, p, a, &mut Pick::default()).unwrap();
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack.last().unwrap().object_id, s);
                pop(g);
                if c.id == 16468 {
                    assert_eq!(life(g, A), 21);
                } else {
                    assert!(!g.battlefield.contains(&s));
                }
            }
        }
        16480 => {
            let s = put(g, &c.def, BF);
            let x = sub(g, Subtype::Demon);
            stock(g, A, 3);
            attack(g, x);
            assert_eq!(g.stack.len(), 1);
            pop(g);
            assert_eq!(life(g, A), 19);
            let mut h = game();
            let a = put(&mut h, &c.def, BF);
            let y = body(&mut h, A);
            attack(&mut h, y);
            let mut d = named("hero-of-bladehold", "Hero of Bladehold");
            d.card.subtypes.push(Subtype::Demon);
            let demon = put(&mut h, &d, BF);
            let delina = put(&mut h, &named("delina-wild-mage", "Delina, Wild Mage"), BF);
            h.force_next_die_roll(1);
            printed(&mut h, delina, true, 0, vec![O(demon)]);
            assert_eq!(tokens(&h).len(), 1);
            assert!(h.current_has_subtype(tokens(&h)[0], Subtype::Demon));
            assert_eq!(h.combat.as_ref().unwrap().attackers.len(), 2);
            pending(&mut h, a, 0);
            assert!(g.battlefield.contains(&s));
        }
        16482 => {
            for matched in [true, false] {
                let g = &mut game();
                let s = put(g, &c.def, BF);
                let mut a = probe(Creature, 1);
                a.card.supertypes.push(ironsmith::Supertype::Legendary);
                a.card.subtypes.push(Subtype::Bear);
                let mut b = probe(Creature, 2);
                if !matched {
                    b.card.card_types.push(Artifact);
                }
                put(g, &a, Library);
                put(g, &b, Library);
                step(g);
                pop(g);
                assert_eq!(tokens(g).len(), 1);
                assert_eq!(g.battlefield.contains(&s), !matched);
            }
        }
        16493 => {
            let x = put(g, &c.def, GY);
            body(g, A);
            put(g, &probe(Land, 0), Hand);
            fund(g, "1bb");
            assert!(offer(g, x).is_some());
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            assert!(offer(g, x).is_none());
        }
        _ => unreachable!(),
    }
}
fn payment(c: &Case) {
    use ironsmith::game_loop::{
        PriorityLoopState, PriorityResponse, apply_priority_response_with_dm,
        mana_ability_is_undo_safe,
    };
    use ironsmith::mana_payment::ManaPaymentResponse;
    let g = &mut game();
    let s = put(g, &c.def, BF);
    g.remove_summoning_sickness(s);
    let x = put(g, &probe(Artifact, 2), Hand);
    let k = g.object(x).unwrap().stable_id;
    let top = put(g, &probe(Land, 1), Library);
    let topkey = g.object(top).unwrap().stable_id;
    fund(g, "1");
    let index = g
        .object(s)
        .unwrap()
        .abilities
        .iter()
        .position(|a| a.is_mana_ability())
        .expect("historical ruling requires a mana ability despite the mill cost (superseded by CR 605.1a)");
    assert!(!mana_ability_is_undo_safe(g, s, index));
    let a = offer(g, x).expect("the milled card and floating mana should cover the artifact");
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(2);
    apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    assert!(state.pending_cast.is_some());
    apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::ManaPaymentPlan(ManaPaymentResponse::Activate {
            source: s,
            ability_index: index,
        }),
        &mut First,
    )
    .unwrap();
    assert!(g.is_tapped(s));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
    let _ = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::ManaPaymentPlan(ManaPaymentResponse::Cancel),
        &mut First,
    );
    assert!(state.pending_cast.is_none() && g.stack.is_empty());
    assert!(
        g.player(A)
            .unwrap()
            .hand
            .contains(&g.find_object_by_stable_id(k).unwrap())
    );
    assert!(
        g.player(A)
            .unwrap()
            .graveyard
            .contains(&g.find_object_by_stable_id(topkey).unwrap())
    );
    assert!(g.is_tapped(s));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
}
fn demonic(c: &Case) {
    let g = &mut game();
    match c.id {
        16503 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            step(g);
            assert_eq!(g.stack.last().unwrap().object_id, s);
            die(g, x);
            for replace in [false, true] {
                let mut h = g.clone();
                if replace {
                    body(&mut h, A);
                }
                pop(&mut h);
                assert_eq!(tokens(&h).len(), usize::from(replace));
            }
        }
        16512 => {
            let s = put(g, &c.def, BF);
            for extra in [false, true] {
                let mut h = g.clone();
                if extra {
                    body(&mut h, A);
                }
                stage(&mut h, Step::Upkeep);
                pop(&mut h);
                assert_eq!(h.battlefield.len(), 1);
                assert!(h.battlefield.contains(&s));
            }
        }
        16515 => {
            let x = put(g, &c.def, Hand);
            stock(g, A, 2);
            fund(g, "1b");
            let mut dm = Pick::default();
            play(g, x, &mut dm);
            assert!(dm.seats.is_empty());
            assert!(g.stack[0].targets.is_empty());
            let y = put(g, &probe(Creature, 2), Library);
            let k = g.object(y).unwrap().stable_id;
            dm.select = Some(y);
            settle(g, &mut dm);
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        16527 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            let y = body(g, A);
            attach(g, s, x);
            fund(g, "3");
            let a = ready(g, s).unwrap();
            act(
                g,
                A,
                a,
                &mut Pick {
                    amount: 3,
                    ..Default::default()
                },
            )
            .unwrap();
            pop(g);
            assert_eq!(g.current_power(x), Some(5));
            attach(g, s, y);
            assert_eq!(g.current_power(y), Some(2));
            die(g, s);
            assert_eq!(g.current_power(x), Some(5));
            ironsmith::turn::execute_cleanup_step(g);
            assert_eq!(g.current_power(x), Some(2));
        }
        16549 => {
            let x = put(g, &probe(Creature, 1), GY);
            let k = g.object(x).unwrap().stable_id;
            let y = put(g, &named("cremate", "Cremate"), Hand);
            fund(g, "b");
            assert!(offer(g, y).is_some());
            let s = put(g, &c.def, BF);
            assert!(offer(g, y).is_none());
            effect(
                g,
                s,
                A,
                Effect::shuffle_graveyard_into_library_player(PlayerFilter::You),
            );
            assert!(
                g.player(A)
                    .unwrap()
                    .library
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        16552 => {
            let s = put(g, &c.def, BF);
            g.add_counters(s, PLUS, 3).unwrap();
            g.add_counters(s, CounterType::Flying, 1).unwrap();
            let x = enter(g, &probe(Creature, 1));
            pending(g, s, 1);
            pop(g);
            assert_eq!(g.counter_count(x, PLUS), 3);
            assert_eq!(g.counter_count(x, CounterType::Flying), 1);
            effect(g, s, A, Effect::create_tokens(probe(Creature, 1), 1));
            pending(g, s, 0);
            assert_eq!(g.counter_count(tokens(g)[0], PLUS), 0);
        }
        16590 => {
            let watcher = g.create_object_from_definition(&named("megrim", "Megrim"), B, BF);
            let v = body(g, A);
            let k = g.object(v).unwrap().stable_id;
            stock(g, A, 2);
            // Start at resolution with both modes already chosen for the kicked spell.
            let x = put(g, &c.def, Zone::Stack);
            let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
            paid.pay_times(0, 1);
            assert!(paid.was_kicked());
            g.object_mut(x).unwrap().optional_costs_paid = paid.clone();
            g.push_to_stack(StackEntry::new(x, A).with_optional_costs_paid(paid.clone()));
            let trigger = entry(g, x, true, 0, vec![O(v), P(A)])
                .with_optional_costs_paid(paid)
                .with_chosen_modes(Some(vec![0, 1]));
            g.push_to_stack(trigger);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(v), P(A)]);
            pop(g);
            let id = g.find_object_by_stable_id(k).unwrap();
            assert!(g.player(A).unwrap().graveyard.contains(&id));
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
            assert_eq!(life(g, A), 20);
            pending(g, watcher, 1);
            pop(g);
            assert_eq!(life(g, A), 18);
        }
        16640 => {
            let y = put(g, &named("izzet-chemister", "Izzet Chemister"), GY);
            let k = g.object(y).unwrap().stable_id;
            let s = enter(g, &c.def);
            assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
            let x = body(g, A);
            let z = body(g, A);
            activate(g, s, vec![]);
            pop(g);
            assert_eq!(g.current_name(s).unwrap(), "Izzet Chemister");
            let t = put(g, &named("opt", "Opt"), GY);
            fund(g, "r");
            activate(g, s, vec![O(t)]);
            pop(g);
            assert_eq!(g.exile.len(), 2);
            ironsmith::turn::execute_cleanup_step(g);
            g.untap(x);
            g.untap(z);
            g.untap(s);
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_name(s).unwrap(), "Dermotaxi");
            activate(g, s, vec![]);
            pop(g);
            assert_eq!(g.current_name(s).unwrap(), "Izzet Chemister");
        }
        _ => unreachable!(),
    }
}
fn descend(c: &Case) {
    let g = &mut game();
    match c.id {
        16642 => {
            for before in [false, true] {
                let g = &mut game();
                for t in [Instant, Artifact, Land] {
                    put(g, &probe(t, 1), GY);
                }
                let x = body(g, A);
                let s = put(g, &named("holy-strength", "Holy Strength"), BF);
                attach(g, s, x);
                if before {
                    die(g, s);
                }
                spell(g, c, vec![]);
                pop(g);
                assert_eq!(tokens(g).len(), usize::from(before));
                sba(g);
                assert!(!g.battlefield.contains(&s));
                assert_eq!(tokens(g).len(), usize::from(before));
            }
        }
        16647 => {
            let s = put(g, &c.def, BF);
            let x = put(g, &probe(Land, 0), Hand);
            let mut q = damage_step(g, combat(s));
            q.entries.retain(|e| e.source == s);
            assert_eq!(q.entries.len(), 1);
            stack(g, q);
            let p = g.current_power(s).unwrap();
            die(g, x);
            assert_eq!(g.current_power(s), Some(p - 1));
            pop(g);
            assert_eq!(life(g, A), 23);
        }
        16654 => {
            let s = put(g, &c.def, BF);
            fund(g, "3www");
            attack(g, s);
            assert_eq!(g.stack.len(), 1);
            pop(g);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 4);
            assert_eq!(tokens(g).len() + g.counter_count(s, PLUS) as usize, 1);
        }
        16656 => {
            let enchantment = put(g, &c.def, BF);
            let s = sub(g, Subtype::Elf);
            change(g, s, Modification::SetSubtypes(vec![Subtype::Bear]));
            assert!(
                g.current_has_subtype(s, Subtype::Bear) && !g.current_has_subtype(s, Subtype::Elf)
            );
            let bear = put(g, &named("grizzly-bears", "Grizzly Bears"), Library);
            let k = g.object(bear).unwrap().stable_id;
            let elf = put(g, &named("llanowar-elves", "Llanowar Elves"), Library);
            let elf_key = g.object(elf).unwrap().stable_id;
            let mut q = damage_step(g, combat(s));
            q.entries.retain(|e| e.source == enchantment);
            assert_eq!(q.entries.len(), 1);
            stack(g, q);
            pop(g);
            assert!(!g.battlefield.contains(&s));
            assert!(
                !g.battlefield
                    .contains(&g.find_object_by_stable_id(elf_key).unwrap()),
                "used printed Elf rather than last known Bear"
            );
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        16663..=16666 => {
            let g = &mut three();
            let s = put(g, &c.def, BF);
            let start = match c.id {
                16663 => 0,
                16665 => 2,
                16666 => 7,
                _ => 1,
            };
            if start > 0 {
                g.add_counters(s, CounterType::Despair, start).unwrap();
            }
            for p in [A, B, C] {
                for _ in 0..2 {
                    body(g, p);
                    g.create_object_from_definition(&probe(Land, 0), p, Hand);
                }
            }
            stage(g, Step::Upkeep);
            if c.id == 16665 {
                die(g, s);
            }
            let mut dm = Pick::default();
            settle(g, &mut dm);
            assert_eq!(
                g.exile.len(),
                match c.id {
                    16663 => 3,
                    16666 => 13,
                    _ => 6,
                }
            );
            if c.id == 16663 {
                let mut players = dm.seats.iter().map(|x| x.0).collect::<Vec<_>>();
                players.dedup();
                assert_eq!(players, vec![A, B, C]);
                assert!(dm.seats.iter().all(|x| x.1 == 0));
            }
            if c.id == 16666 {
                assert!(g.battlefield.is_empty());
                for p in [A, B, C] {
                    assert!(g.player(p).unwrap().hand.is_empty());
                }
            }
        }
        _ => unreachable!(),
    }
}
fn desert(c: &Case) {
    let g = &mut game();
    match c.id {
        16681 => {
            let s = put(g, &c.def, BF);
            for i in 1..=3 {
                put(g, &probe(Creature, i), GY);
            }
            effect(
                g,
                s,
                A,
                Effect::shuffle_graveyard_into_library_player(PlayerFilter::You),
            );
            assert_eq!(g.player(A).unwrap().library.len(), 3);
            pending(g, s, 1);
            pop(g);
            assert_eq!(tokens(g).len(), 1);
            assert!(g.current_has_subtype(tokens(g)[0], Subtype::Bat));
        }
        16683 => {
            for sacrifice in [false, true] {
                let g = &mut three();
                let s = put(g, &c.def, BF);
                let x = body(g, B);
                stage(g, Step::BeginCombat);
                assert_eq!(g.stack.len(), 1);
                assert!(g.stack[0].targets.is_empty());
                assert!(g.combat.as_ref().is_none_or(|t| t.attackers.is_empty()));
                settle(
                    g,
                    &mut Pick {
                        no: !sacrifice,
                        select: sacrifice.then_some(x),
                        ..Default::default()
                    },
                );
                assert_eq!(g.battlefield.contains(&x), !sacrifice);
                assert_eq!(g.is_tapped(s), sacrifice, "sacrifice should tap the Demon");
                assert_eq!(g.counter_count(s, PLUS), sacrifice as u32);
                if !sacrifice {
                    g.remove_summoning_sickness(s);
                    g.turn.step = Some(Step::DeclareAttackers);
                    assert!(super::myriad::attacks(g, &[(s, B)]));
                    assert!(super::myriad::attacks(g, &[(s, C)]));
                }
            }
        }
        16686 => {
            for high in [false, true] {
                let g = &mut game();
                let x = put(g, &named("tarmogoyf", "Tarmogoyf"), GY);
                let y = put(g, &named("grizzly-bears", "Grizzly Bears"), GY);
                let k = g.object(if high { x } else { y }).unwrap().stable_id;
                if high {
                    put(g, &probe(Instant, 1), GY);
                    put(g, &probe(Land, 0), GY);
                }
                let s = enter(g, &c.def);
                pending(g, s, 1);
                pop(g);
                assert!(
                    g.player(A)
                        .unwrap()
                        .hand
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
            }
        }
        16691 | 16692 => {
            let d = named("desert", "Desert");
            let before = put(g, &d, BF);
            let k = g.object(before).unwrap().stable_id;
            effect(g, before, A, Effect::sacrifice_source());
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
            let s = put(g, &c.def, BF);
            let x = put(g, &d, BF);
            let j = g.object(x).unwrap().stable_id;
            effect(g, x, A, Effect::sacrifice_source());
            pending(g, s, 1);
            pop(g);
            step(g);
            assert_eq!(g.stack.len(), 1);
            if c.id == 16692 {
                let id = g.find_object_by_stable_id(j).unwrap();
                g.move_object_by_effect(id, Hand).unwrap();
            }
            pop(g);
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
            let id = g.find_object_by_stable_id(j).unwrap();
            assert_eq!(
                g.object(id).unwrap().zone,
                if c.id == 16692 { Hand } else { BF }
            );
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "defend" => defend(c),
        "del" => del(c),
        "demon" => demon(c),
        "demonic" => demonic(c),
        "historical:mill" => payment(c),
        "descend" => descend(c),
        "desert" => desert(c),
        _ => unreachable!(),
    }
}
