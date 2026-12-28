//! Dauntless Escort to Defender of Chaos.
use super::myriad::{act, fund};
use super::*;
use CardType::{Artifact, Creature, Enchantment, Instant, Land};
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
    fn decide_counters(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::CountersContext,
    ) -> Vec<(CounterType, u32)> {
        c.available_counters
            .iter()
            .filter(|(k, _)| *k == PLUS)
            .map(|(k, n)| (*k, (*n).min(c.max_total as u32)))
            .collect()
    }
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
use ironsmith::{
    ObjectFilter, PlayerFilter, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    special_actions::perform_activate_mana_ability,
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
fn early(c: &Case) {
    let g = &mut game();
    match c.id {
        15491 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            activate(g, s, vec![]);
            pop(g);
            g.set_current_controller(x, B).unwrap();
            let y = body(g, A);
            effect(g, x, B, Effect::destroy_all(ObjectFilter::creature()));
            assert!(g.battlefield.contains(&x) && !g.battlefield.contains(&y));
        }
        15510 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            let y = body(g, B);
            fund(g, "bb");
            assert!(ready(g, s).is_none());
            block(g, x, Some(y));
            activate(g, s, vec![O(y)]);
            pop(g);
            assert!(!g.battlefield.contains(&s) && !g.battlefield.contains(&y));
            assert!(g.battlefield.contains(&x));
        }
        15530 => {
            let s = put(g, &c.def, BF);
            let watcher = put(g, &named("waste-not", "Waste Not"), BF);
            let x = g.create_object_from_definition(&probe(Creature, 2), B, Hand);
            let k = g.object(x).unwrap().stable_id;
            effect(
                g,
                s,
                A,
                Effect::discard_player(1, PlayerFilter::Specific(B), false),
            );
            assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
            pending(g, watcher, 1);
            pop(g);
            assert_eq!(tokens(g).len(), 1);
            assert!(g.current_has_subtype(tokens(g)[0], Subtype::Zombie));
        }
        15538 => {
            for n in 0..=2 {
                let g = &mut game();
                for _ in 0..n {
                    g.create_object_from_definition(&probe(Land, 1), B, Hand);
                }
                spell(g, c, vec![P(B)]);
                pop(g);
                assert_eq!(life(g, B), 18);
                assert_eq!(g.player(B).unwrap().graveyard.len(), n);
            }
        }
        15554 => {
            let s = put(g, &c.def, BF);
            stock(g, A, 4);
            effect(g, s, A, Effect::gain_life(3));
            pending(g, s, 1);
            fund(g, "6");
            pop(g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 4);
            assert!(g.stack.is_empty());
        }
        15559 => {
            for modes in [vec![0], vec![1], vec![0, 1]] {
                let g = &mut game();
                let x = put(g, &probe(Enchantment, 1), GY);
                let y = add(g, Enchantment, 2);
                let s = put(g, &c.def, Hand);
                fund(g, "2ww");
                let targets = modes.iter().map(|&i| O([x, y][i])).collect::<Vec<_>>();
                play(
                    g,
                    s,
                    &mut Pick {
                        target: targets.clone(),
                        modes: modes.clone(),
                        ..Default::default()
                    },
                );
                assert_eq!(g.stack.last().unwrap().chosen_modes.as_ref(), Some(&modes));
                assert_eq!(g.stack.last().unwrap().targets, targets);
                settle(
                    g,
                    &mut Pick {
                        modes: vec![1],
                        ..Default::default()
                    },
                );
                assert_eq!(
                    g.player(A).unwrap().hand.len(),
                    usize::from(modes.contains(&0))
                );
                assert_eq!(g.battlefield.contains(&y), !modes.contains(&1));
            }
        }
        15561 => {
            let s = g.create_object_from_definition(&c.def, B, BF);
            let x = put(g, &named("forest", "Forest"), BF);
            attach(g, s, x);
            struct Colors;
            impl DecisionMaker for Colors {
                fn decide_colors(
                    &mut self,
                    _: &GameState,
                    c: &ironsmith::decisions::context::ColorsContext,
                ) -> Vec<ironsmith::Color> {
                    assert_eq!(c.player, A);
                    vec![ironsmith::Color::Red, ironsmith::Color::Blue]
                }
            }
            let i = compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find_map(|a| match a {
                    LegalAction::ActivateManaAbility {
                        source,
                        ability_index,
                    } if source == x => Some(ability_index),
                    _ => None,
                })
                .unwrap();
            perform_activate_mana_ability(g, A, x, i, &mut Colors).unwrap();
            // The activation queues the mana event. Trigger processing
            // resolves mana abilities immediately, without using the stack.
            let mut queue = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut queue).unwrap();
            put_triggers_on_stack_with_dm(g, &mut queue, &mut Colors).unwrap();
            assert!(g.stack.is_empty());
            let p = &g.player(A).unwrap().mana_pool;
            assert_eq!((p.green, p.red, p.blue), (1, 1, 1));
            assert_eq!(g.player(B).unwrap().mana_pool.total(), 0);
        }
        15575 => {
            let s = enter(g, &c.def);
            let p = g.current_power(s).unwrap();
            pending(g, s, 1);
            pop(g);
            assert_eq!(g.current_power(s), Some(p + 1));
            assert!(g.object_has_ability(s, &StaticAbility::vigilance()));
        }
        15590 | 15596 => {
            let s = put(g, &c.def, BF);
            let x = put(g, &probe(Creature, 2), Zone::Exile);
            let k = g.object(x).unwrap().stable_id;
            g.add_exiled_with_source_link(s, x);
            let y = body(g, A);
            g.add_counters(y, PLUS, 2).unwrap();
            fund(g, "2");
            assert!(offer(g, x).is_none());
            g.add_counters(y, PLUS, 1).unwrap();
            let mut h = g.clone();
            h.turn.phase = Phase::Combat;
            h.turn.step = Some(Step::BeginCombat);
            assert!(offer(&h, x).is_none());
            let mut h = g.clone();
            h.set_current_controller(s, B).unwrap();
            assert!(offer(&h, x).is_none());
            play(
                g,
                x,
                &mut Pick {
                    select: Some(y),
                    ..Default::default()
                },
            );
            assert_eq!(g.counter_count(y, PLUS), 0);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            die(g, s);
            pop(g);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        15611 | 15927 => {
            let s = put(g, &c.def, BF);
            let mut d = probe(Creature, 2);
            d.card.subtypes.push(Subtype::Rogue);
            let x = g.create_object_from_definition(&d, B, BF);
            block(g, s, Some(x));
            if c.id == 15611 {
                g.add_counters(x, PLUS, 1).unwrap();
                assert_eq!(g.current_power(x), Some(3));
            } else {
                change(g, x, Modification::RemoveSubtypes(vec![Subtype::Rogue]));
                assert!(!g.current_has_subtype(x, Subtype::Rogue));
            }
            assert!(ironsmith::combat_state::is_blocked(
                g.combat.as_ref().unwrap(),
                s
            ));
            let t = g.combat.clone().unwrap();
            damage_step(g, t);
            assert_eq!(life(g, B), 20);
            assert!(g.damage_on(s) > 0);
        }
        15612 | 15613 => {
            let d = if c.id == 15612 {
                named("forest", "Forest")
            } else {
                named("village-rites", "Village Rites")
            };
            let x = g.create_object_from_definition(&d, B, Library);
            let k = g.object(x).unwrap().stable_id;
            let s = put(g, &c.def, BF);
            attack(g, s);
            let t = g.combat.clone().unwrap();
            let q = damage_step(g, t);
            stack(g, q);
            pop(g);
            let id = g.find_object_by_stable_id(k).unwrap();
            assert!(g.exile.contains(&id));
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.combat = None;
            assert!(offer(g, id).is_none());
            if c.id == 15612 {
                assert_eq!(life(g, A), 20);
                assert!(
                    !compute_legal_actions(g, A)
                        .unwrap()
                        .contains(&LegalAction::PlayLand { land_id: id })
                );
            } else {
                assert_eq!(life(g, A), 21);
                fund(g, "r");
                play(g, id, &mut Pick::default());
                assert!(!g.battlefield.contains(&s));
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            }
        }
        15620 => {
            let w = put(g, &named("soul-warden", "Soul Warden"), BF);
            let s = enter(g, &c.def);
            assert!(!g.current_has_card_type(s, Creature));
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            assert_eq!(q.entries.len(), 1);
            assert_eq!(q.entries[0].source, s);
            stack(g, q);
            pop(g);
            assert_eq!(g.current_power(s), Some(5));
            pending(g, w, 0);
        }
        _ => unreachable!(),
    }
}
fn daylight(c: &Case) {
    let g = &mut game();
    match c.id {
        15631 => {
            let x = put(g, &named("solemn-simulacrum", "Solemn Simulacrum"), BF);
            let y = put(
                g,
                &named("kozilek-butcher-of-truth", "Kozilek, Butcher of Truth"),
                BF,
            );
            let k = g.object(y).unwrap().stable_id;
            let t = put(g, &c.def, Zone::Stack);
            g.push_to_stack(StackEntry::new(t, A).with_x(10));
            pop(g);
            assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            assert_eq!(q.entries.len(), 1);
            let id = g.find_object_by_stable_id(k).unwrap();
            assert!(g.player(A).unwrap().graveyard.contains(&id));
            assert_eq!(q.entries[0].source, id);
        }
        15640 | 15641 => {
            for own in [false, true] {
                let g = &mut game();
                if !own {
                    g.turn.active_player = B;
                }
                let watcher = put(g, &named("psychosis-crawler", "Psychosis Crawler"), BF);
                put(g, &probe(Land, 0), Hand);
                for p in [A, B] {
                    stock(g, p, 9);
                }
                let x = put(g, &named("supreme-verdict", "Supreme Verdict"), Zone::Stack);
                let k = g.object(x).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(x, A));
                assert!(!g.can_be_countered(x));
                spell(g, c, vec![]);
                pop(g);
                assert_eq!(g.player(A).unwrap().hand.len(), 7);
                assert_eq!(g.stack.len(), usize::from(!own));
                if own {
                    assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
                    assert!(g.turn_store.end_turn_procedure_pending);
                    let mut runner = ironsmith::TurnRunner::from_state_for_sync(
                        ironsmith::TurnRunnerState::FirstMainPriority,
                    );
                    let mut cleanup = TriggerQueue::new();
                    runner.advance(g, &mut cleanup).unwrap();
                    assert_eq!(g.turn.step, Some(Step::Cleanup));
                }
                pending(g, watcher, if own { 0 } else { 7 });
            }
        }
        15662 | 15663 => {
            let x = put(g, &named("invisible-stalker", "Invisible Stalker"), BF);
            let trample = c.id == 15662;
            if trample {
                change(g, x, Modification::AddAbility(StaticAbility::trample()));
            }
            block(g, x, None);
            g.combat.as_mut().unwrap().block_declaration_complete = true;
            spell(g, c, vec![O(x)]);
            pop(g);
            let t = g.combat.clone().unwrap();
            assert!(ironsmith::combat_state::is_blocked(&t, x));
            damage_step(g, t);
            assert_eq!(life(g, B), if trample { 19 } else { 20 });
        }
        15704 => {
            let x = sub(g, Subtype::Rogue);
            let y = body(g, B);
            g.remove_summoning_sickness(x);
            spell(g, c, vec![]);
            pop(g);
            assert_eq!(g.current_power(x), Some(3));
            activate(g, x, vec![O(y)]);
            g.add_counters(x, PLUS, 1).unwrap();
            die(g, x);
            pop(g);
            assert_eq!(g.damage_on(y), 4);
        }
        15713 | 15718 => {
            let s = put(g, &c.def, BF);
            let x = body(g, if c.id == 15718 { A } else { B });
            g.set_current_controller(x, B).unwrap();
            attach(g, s, x);
            for p in [A, B] {
                stock(g, p, 4);
            }
            if c.id == 15713 {
                effect(g, x, B, Effect::destroy_all(ObjectFilter::permanent()));
                assert!(!g.battlefield.contains(&s));
            } else {
                die(g, x);
            }
            pending(g, s, 1);
            pop(g);
            assert_eq!(g.exile.len(), 2);
            let owner = if c.id == 15718 { A } else { B };
            assert!(
                g.exile
                    .iter()
                    .all(|&id| g.object(id).unwrap().owner == owner)
            );
        }
        15737 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            let y = body(g, B);
            let z = body(g, A);
            attach(g, s, x);
            let q = block(g, x, Some(y));
            stack(g, q);
            attach(g, s, z);
            pop(g);
            assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
            assert!(g.battlefield.contains(&z));
        }
        15739 => {
            let s = put(g, &c.def, BF);
            let ids = [
                put(g, &probe(Creature, 1), GY),
                put(g, &probe(Instant, 2), GY),
                put(g, &probe(Land, 0), GY),
            ];
            let mut counts = [0usize; 3];
            for i in 1..=150 {
                let mut h = g.clone();
                h.set_random_seed(i * 0x9e3779b9);
                printed(&mut h, s, true, 1, vec![]);
                let idx = ids
                    .iter()
                    .position(|id| !h.player(A).unwrap().graveyard.contains(id))
                    .unwrap();
                counts[idx] += 1;
                assert_eq!(h.battlefield.len(), 1 + usize::from(idx == 0));
                assert_eq!(h.player(A).unwrap().hand.len(), usize::from(idx != 0));
            }
            assert!(
                counts.iter().all(|&n| (24..=76).contains(&n)),
                "sample frequencies {counts:?}"
            );
        }
        15754 | 15755 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            let k = g.object(x).unwrap().stable_id;
            g.set_soulbond_pair(s, x);
            g.refresh_continuous_state().unwrap();
            fund(g, "2uu");
            activate(g, x, vec![]);
            let mut h = g.clone();
            activate(&mut h, s, vec![]);
            assert_eq!(h.stack.len(), 2);
            pop(g);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert_ne!(x, y);
            assert!(g.battlefield.contains(&y));
            assert_eq!(g.soulbond_partner(s), None);
            g.turn.priority_player = Some(A);
            assert!(ready(g, s).is_none());
            pending(g, s, 1);
            pop(g);
            assert_eq!(g.soulbond_partner(s), Some(y));
        }
        15771 | 15773 => {
            let s = enter(g, &c.def);
            pending(g, s, 1);
            pop(g);
            g.untap(s);
            let w = enter(g, &named("karn-living-legacy", "Karn, Living Legacy"));
            if c.id == 15773 {
                activate(g, w, vec![]);
                assert_eq!(g.stack.len(), 1);
                activate(g, s, vec![O(w)]);
                pop(g);
                assert!(g.is_tapped(w));
                pop(g);
                assert_eq!(tokens(g).len(), 1);
            } else {
                g.set_current_controller(w, B).unwrap();
                activate(g, s, vec![O(w)]);
                pop(g);
                assert!(g.is_tapped(w));
                let x = body(g, A);
                g.remove_summoning_sickness(x);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                let mut t = CombatState::default();
                ironsmith::apply_attacker_declarations(
                    g,
                    &mut t,
                    &mut TriggerQueue::new(),
                    &[AttackerDeclaration {
                        creature: x,
                        target: AttackTarget::Planeswalker(w),
                    }],
                )
                .unwrap();
                let n = g.counter_count(w, CounterType::Loyalty);
                damage_step(g, t);
                assert_eq!(g.counter_count(w, CounterType::Loyalty), n - 2);
            }
        }
        _ => unreachable!(),
    }
}
fn designs(g: &mut GameState, s: ObjectId, x: ObjectId, p: PlayerId) {
    let (triggers, active) = ironsmith::triggers::check_state_triggers(g, &[]);
    g.effect_store.active_state_trigger_conditions = active;
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    for e in triggers {
        if e.source == s {
            q.add(e)
        }
    }
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            target: vec![O(x)],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(g.stack.last().unwrap().controller, p);
}
fn dead(c: &Case) {
    let g = &mut game();
    match c.id {
        15810 => {
            let id = put(g, &c.def, Hand);
            let proof = put(g, &probe(Artifact, 6), GY);
            let d = named("forest", "Forest");
            for z in [Hand, Library, GY] {
                g.create_object_from_definition(&d, B, z);
            }
            stock(g, B, 2);
            fund(g, "3bb");
            play(
                g,
                id,
                &mut Pick {
                    optional: true,
                    select: Some(proof),
                    ..Default::default()
                },
            );
            assert_eq!(g.exile.len(), 1);
            pop(g);
            assert_eq!(g.exile.len(), 4);
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
        }
        15812 | 15813 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            let y = body(g, B);
            g.add_counters(s, CounterType::Plot, 4).unwrap();
            g.turn.priority_player = Some(B);
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, 2);
            let a = compute_legal_actions(g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
                .unwrap();
            act(g, B, a, &mut First).unwrap();
            assert_eq!(g.stack.last().unwrap().controller, B);
            pop(g);
            assert_eq!(g.counter_count(s, CounterType::Plot), 5);
            designs(g, s, x, A);
            if c.id == 15812 {
                for swap in [true, false] {
                    let mut h = g.clone();
                    if swap {
                        h.set_current_controller(s, B).unwrap();
                    } else {
                        die(&mut h, x);
                    }
                    pop(&mut h);
                    assert!(h.battlefield.contains(&s));
                    designs(&mut h, s, y, if swap { B } else { A });
                    pop(&mut h);
                    assert!(!h.battlefield.contains(&s) && !h.battlefield.contains(&y));
                }
            } else {
                pop(g);
                assert!(!g.battlefield.contains(&s) && !g.battlefield.contains(&x));
            }
        }
        15827 => {
            let x = put(g, &named("serra-angel", "Serra Angel"), BF);
            let s = enter(g, &c.def);
            pending(g, s, 1);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
            pop(g);
            assert_eq!(g.damage_on(x), 3);
        }
        15828 => {
            let x = creature(g, "Witness", 2, 2);
            let s = put(g, &c.def, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A).with_chosen_modes(Some(vec![0, 1])));
            pop(g);
            assert_eq!(g.damage_on(x), 3);
            assert!(g.object_has_ability(x, &StaticAbility::lifelink()));
            sba(g);
            assert!(!g.battlefield.contains(&x));
        }
        15841 | 15842 => {
            for n in 0..=2 {
                let g = &mut game();
                for _ in 0..n {
                    put(g, &c.def, GY);
                }
                let d = if c.id == 15841 {
                    put(g, &named("maskwood-nexus", "Maskwood Nexus"), BF);
                    probe(Creature, 1)
                } else {
                    named("champion-of-the-parish", "Champion of the Parish")
                };
                let x = enter(g, &d);
                assert!(g.current_has_subtype(x, Subtype::Human));
                assert_eq!(g.counter_count(x, PLUS), n);
            }
        }
        15850 => {
            let x = put(g, &named("dryad-arbor", "Dryad Arbor"), BF);
            let y = add(g, Land, 1);
            let s = put(g, &c.def, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A).with_x(1));
            settle(
                g,
                &mut Pick {
                    select: Some(x),
                    ..Default::default()
                },
            );
            assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
            assert_eq!(life(g, A), 19);
        }
        15852 => {
            let x = creature(g, "A", 1, 1);
            let y =
                g.create_object_from_definition(&named("grizzly-bears", "Grizzly Bears"), B, BF);
            let z = body(g, A);
            spell(g, c, vec![]);
            pop(g);
            assert_eq!(life(g, A), 20);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas(g, &mut q).unwrap();
            try_drain_pending_trigger_events(g, &mut q).unwrap();
            assert!(
                !g.battlefield.contains(&x)
                    && !g.battlefield.contains(&y)
                    && g.battlefield.contains(&z)
            );
            stack(g, q);
            assert_eq!(g.stack.len(), 2);
            pop(g);
            pop(g);
            assert_eq!(life(g, A), 22);
        }
        15875 => {
            let g = &mut three();
            spell(g, c, vec![P(B)]);
            pop(g);
            let ids = tokens(g);
            assert_eq!(ids.len(), 2);
            for p in [A, C] {
                assert!(ids.iter().any(|&x| g.current_controller(x) == Some(p)
                    && g.current_has_subtype(x, Subtype::Dragon)));
            }
        }
        15887 | 15888 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            let d = put(g, &probe(Creature, 1), Library);
            let k = g.object(d).unwrap().stable_id;
            put(g, &probe(Land, 1), Library);
            if c.id == 15888 {
                change(g, s, Modification::AddCardTypes(vec![Creature]));
                g.add_counters(s, PLUS, 3).unwrap();
                fund(g, "1");
                activate(g, s, vec![]);
                assert_eq!(g.stack.len(), 2);
            } else {
                die(g, x);
                pending(g, s, 1);
            }
            assert!(g.stack.last().unwrap().targets.is_empty());
            pop(g);
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        _ => unreachable!(),
    }
}
fn death(c: &Case) {
    let g = &mut game();
    match c.id {
        15913 => {
            let s = put(g, &c.def, BF);
            let x = body(g, B);
            let y = put(g, &named("vampire-lacerator", "Vampire Lacerator"), Hand);
            fund(g, "b");
            play(
                g,
                y,
                &mut Pick {
                    target: vec![O(x)],
                    ..Default::default()
                },
            );
            assert_eq!(g.stack.last().unwrap().object_id, s);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
            for tap in [false, true] {
                let mut h = g.clone();
                if tap {
                    h.tap(x);
                }
                pop(&mut h);
                assert_eq!(h.battlefield.contains(&x), !tap);
            }
        }
        15914 => {
            for n in [4, 5] {
                let g = &mut game();
                for _ in 0..n {
                    body(g, B);
                }
                let x = put(g, &c.def, Hand);
                let k = g.object(x).unwrap().stable_id;
                fund(g, "5bb");
                play(g, x, &mut Pick::default());
                pop(g);
                let s = g.find_object_by_stable_id(k).unwrap();
                pending(g, s, usize::from(n == 5));
                if n == 5 {
                    pop(g);
                }
                assert_eq!(g.battlefield.len(), if n == 5 { 1 } else { 5 });
                assert!(g.battlefield.contains(&s));
            }
        }
        15917 => {
            let s = put(g, &c.def, BF);
            assert!(ready(g, s).is_none());
            g.add_counters(s, PLUS, 1).unwrap();
            activate(g, s, vec![P(B)]);
            assert_eq!(g.counter_count(s, PLUS), 0);
            pop(g);
            assert_eq!(life(g, B), 19);
        }
        15919 => {
            for early in [false, true] {
                let g = &mut game();
                for ty in [Artifact, Instant, Land] {
                    put(g, &probe(ty, 2), GY);
                }
                let s = put(g, &c.def, BF);
                let y = body(g, B);
                let x = creature(g, "Ally", 1, 1);
                let z = body(g, B);
                let mut t = blocked(s, y);
                if early {
                    die(g, x);
                } else {
                    t.attackers.push(AttackerInfo {
                        creature: x,
                        target: AttackTarget::Player(B),
                    });
                    t.blocked_attackers.insert(x);
                    t.blockers.insert(x, vec![z]);
                }
                damage_step(g, t);
                sba(g);
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.battlefield.contains(&y), !early);
            }
        }
        15934 => {
            for artifact in [true, false] {
                let g = &mut game();
                let mut d = probe(if artifact { Creature } else { Instant }, 1);
                if artifact {
                    d.card.card_types.push(Artifact);
                }
                put(g, &d, GY);
                let s = enter(g, &c.def);
                let n = g.current_power(s).unwrap();
                pending(g, s, 1);
                pop(g);
                assert_eq!(life(g, A), if artifact { 22 } else { 20 });
                assert_eq!(g.current_power(s), Some(n + i32::from(!artifact)));
            }
        }
        15949 => {
            let s = put(g, &c.def, GY);
            let k = g.object(s).unwrap().stable_id;
            let t = body(g, A);
            put(g, &probe(Creature, 1), Library);
            effect(
                g,
                t,
                A,
                Effect::manifest_top_card_of_library(PlayerFilter::You),
            );
            let x = *g.battlefield.iter().find(|&&i| g.is_face_down(i)).unwrap();
            effect(
                g,
                t,
                A,
                Effect::new(ironsmith::effects::TurnFaceUpEffect {
                    target: ChooseSpec::SpecificObject(x),
                }),
            );
            pending(g, s, 1);
            let mut forms = vec![];
            for (no, last) in [(true, false), (false, false), (false, true)] {
                let mut h = g.clone();
                settle(
                    &mut h,
                    &mut Pick {
                        no,
                        last,
                        ..Default::default()
                    },
                );
                let id = h.find_object_by_stable_id(k).unwrap();
                assert_eq!(h.battlefield.contains(&id), !no);
                if !no {
                    forms.push(h.is_face_down(id));
                }
            }
            forms.sort();
            assert_eq!(forms, [false, true]);
        }
        15950..=15952 => {
            let s = put(g, &c.def, BF);
            let k = g.object(s).unwrap().stable_id;
            die(g, s);
            pending(g, s, 1);
            pop(g);
            let mut x = tokens(g)[0];
            if c.id == 15950 {
                effect(
                    g,
                    x,
                    A,
                    Effect::create_token_copy(ChooseSpec::SpecificObject(x)),
                );
                x = *tokens(g).iter().find(|&&i| i != x).unwrap();
            }
            g.remove_summoning_sickness(x);
            fund(g, "3wbb");
            activate(g, x, vec![]);
            assert!(g.stack.last().unwrap().targets.is_empty());
            let orig = g.find_object_by_stable_id(k).unwrap();
            g.move_object_by_effect(orig, Zone::Exile).unwrap();
            let y = put(g, &c.def, GY);
            let key = g.object(y).unwrap().stable_id;
            pop(g);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
        15960 => {
            let x = body(g, B);
            spell(g, c, vec![O(x)]);
            pop(g);
            effect(
                g,
                x,
                B,
                Effect::regenerate(ChooseSpec::SpecificObject(x), Until::EndOfTurn),
            );
            let mut outcomes = vec![];
            for last in [false, true] {
                let mut h = g.clone();
                for n in 0..2 {
                    h.push_to_stack(StackEntry::ability(
                        x,
                        B,
                        vec![Effect::destroy(ChooseSpec::SpecificObject(x))],
                    ));
                    settle(
                        &mut h,
                        &mut Pick {
                            last,
                            ..Default::default()
                        },
                    );
                    assert!(h.battlefield.contains(&x));
                    if n == 0 {
                        outcomes.push(h.current_controller(x).unwrap());
                    } else {
                        assert_eq!(h.current_controller(x), Some(A));
                    }
                }
            }
            assert!(outcomes.contains(&A) && outcomes.contains(&B));
        }
        _ => unreachable!(),
    }
}
fn dice(c: &Case) {
    let g = &mut game();
    let s = put(g, &c.def, BF);
    match c.id {
        16077 => {
            let x = put(
                g,
                &named("contact-other-plane", "Contact Other Plane"),
                Zone::Stack,
            );
            stock(g, A, 4);
            g.force_next_die_roll(2);
            g.push_to_stack(StackEntry::new(x, A));
            pop(g);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
            assert_eq!(life(g, B), 20);
            pending(g, s, 1);
            pop(g);
            assert_eq!(life(g, B), 19);
        }
        16078 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Wheel")
                .card_types(vec![Artifact])
                .subtypes(vec![Subtype::Attraction])
                .attraction_lights(vec![2, 6])
                .with_spell_effect(vec![Effect::gain_life(3)])
                .build();
            g.enable_attractions(vec![(
                A,
                ironsmith::game_state::AttractionDeckFormat::Limited,
                vec![d; 3],
            )])
            .unwrap();
            printed(g, s, true, 0, vec![]);
            assert_eq!(g.face_up_attractions().len(), 1);
            g.force_next_die_roll(2);
            let mut q = TriggerQueue::new();
            assert_eq!(
                ironsmith::game_loop::roll_to_visit_attractions(g, &mut q).unwrap(),
                Some(2)
            );
            assert_eq!(q.entries.len(), 2);
            let mut h = g.clone();
            let mut q2 = q.clone();
            put_triggers_on_stack_with_dm(&mut h, &mut q2, &mut First).unwrap();
            stack(g, q);
            assert_ne!(
                h.stack.last().unwrap().object_id,
                g.stack.last().unwrap().object_id
            );
            pop(&mut h);
            pop(g);
            assert_ne!(life(g, A), life(&h, A));
            pop(g);
            pop(&mut h);
            assert_eq!((life(g, A), life(&h, A)), (24, 24));
        }
        16079 => {
            for n in [2, 2, 4] {
                g.force_next_die_roll(n);
            }
            effect(
                g,
                s,
                A,
                Effect::new(
                    ironsmith::effects::RollDiceChooseResultEffect::new(PlayerFilter::You, 3, 6)
                        .with_total(None),
                ),
            );
            pending(g, s, 3);
            for _ in 0..3 {
                pop(g);
            }
            assert_eq!(life(g, A), 22);
            assert_eq!(life(g, B), 18);
        }
        16080 => {
            for sides in [6, 12, 20] {
                for n in [1, 2, 4, 6] {
                    let mut h = g.clone();
                    put(&mut h, &probe(Creature, 1), GY);
                    h.force_next_die_roll(n);
                    effect(&mut h, s, A, Effect::roll_die(sides, PlayerFilter::You));
                    pending(&mut h, s, usize::from(n != 1));
                    if n != 1 {
                        pop(&mut h);
                    }
                    assert_eq!(life(&h, B), if n == 2 { 19 } else { 20 });
                    assert_eq!(h.player(A).unwrap().hand.len(), usize::from(n == 6));
                }
            }
        }
        _ => unreachable!(),
    }
}
fn dec(c: &Case) {
    let g = &mut game();
    match c.id {
        15975 => {
            for d in &c.faces {
                g.register_linked_face_definition(d);
            }
            stock(g, B, 2);
            let d = c
                .faces
                .iter()
                .find(|d| d.card.name == "Expensive Taste")
                .unwrap();
            let s = put(g, d, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![P(B)]));
            pop(g);
            let mut seen = 0;
            for &x in &g.exile {
                if g.object(x).unwrap().owner == B {
                    seen += 1;
                    assert!(g.is_face_down(x));
                    assert!(g.can_player_look_at_face_down_exiled_card(x, A));
                    assert!(!g.can_player_look_at_face_down_exiled_card(x, B));
                }
            }
            assert_eq!(seen, 2);
        }
        16009 => {
            let s = put(g, &c.def, BF);
            let x = body(g, A);
            let y = body(g, B);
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
                    target: vec![O(x), O(y)],
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(g.stack.last().unwrap().targets, vec![O(x), O(y)]);
            pop(g);
            assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 0);
            assert_eq!(g.counter_count(y, CounterType::MinusOneMinusOne), 1);
        }
        16022 => {
            let x = body(g, A);
            let s = put(g, &c.def, Hand);
            let k = g.object(s).unwrap().stable_id;
            fund(g, "91");
            play(g, s, &mut Pick::default());
            assert_eq!(g.stack.len(), 2);
            pop(g);
            assert_eq!(g.current_power(x), Some(4));
            pop(g);
            let id = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.current_power(id), Some(7));
        }
        16033 => {
            let defs = super::subject(
                &serde_json::json!({"route":"breaking-entering","faces":["Breaking","Entering"]}),
            );
            for d in &defs {
                g.register_linked_face_definition(d);
            }
            let s = put(g, &c.def, BF);
            fund(g, "u");
            for chosen in 0..2 {
                for cast in 0..3 {
                    let mut h = g.clone();
                    h.set_chosen_named_option(s, defs[chosen].card.name.clone());
                    let id = put(&mut h, &defs[cast % 2], Zone::Stack);
                    let mut e = StackEntry::new(id, A);
                    if cast == 2 {
                        h.object_mut(id)
                            .unwrap()
                            .apply_fused_split_spell_overlay(&defs[1]);
                        e = e.with_casting_method(ironsmith::CastingMethod::Fuse);
                    }
                    h.push_to_stack(e);
                    h.refresh_continuous_state().unwrap();
                    assert_eq!(ready(&h, s).is_some(), cast == chosen || cast == 2);
                }
            }
        }
        16114 | 16117 => {
            // Deep Space 9 has an anthem threshold without printed creature stats.
            // Pair with a spacecraft sharing the station rules that does have them.
            let craft = named("atmospheric-greenhouse", "Atmospheric Greenhouse");
            for z in [GY, Hand, Library] {
                for d in [&c.def, &craft] {
                    let id = put(g, d, z);
                    assert!(!g.current_has_card_type(id, Creature));
                    assert_eq!(g.current_power(id), None);
                }
            }
            let station = put(g, &c.def, BF);
            let x = put(g, &craft, BF);
            g.add_counters(x, CounterType::Charge, 7).unwrap();
            assert!(!g.current_has_card_type(x, Creature));
            g.add_counters(x, CounterType::Charge, 1).unwrap();
            assert!(g.current_has_card_type(x, Creature));
            let p = g.current_power(x).unwrap();
            assert!(g.object_has_ability(x, &StaticAbility::flying()));
            g.add_counters(station, CounterType::Charge, 9).unwrap();
            assert!(!g.current_has_card_type(station, Creature));
            assert_eq!(g.current_power(x), Some(p + 3));
        }
        16142 => {
            for pay in [false, true] {
                let g = &mut game();
                let s = enter(g, &c.def);
                if pay {
                    put(g, &probe(Land, 0), Hand);
                }
                g.next_turn();
                g.next_turn();
                g.mark_upkeep_began(A);
                stage(g, Step::Upkeep);
                assert_eq!(g.stack.len(), 1);
                pop(g);
                assert_eq!(g.battlefield.contains(&s), pay);
                assert!(g.player(A).unwrap().hand.is_empty());
            }
        }
        16156 => {
            let s = put(g, &c.def, BF);
            let x = body(g, B);
            die(g, x);
            let y = g.create_object_from_definition(&probe(Creature, 4), B, BF);
            fund(g, "9");
            let a = ready(g, s).unwrap();
            act(
                g,
                A,
                a,
                &mut Pick {
                    amount: 4,
                    target: vec![O(y)],
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            pop(g);
            assert!(!g.battlefield.contains(&y));
        }
        16180 => {
            let x = put(g, &c.def, Hand);
            fund(g, "1u");
            let land = put(g, &named("forest", "Forest"), BF);
            let i = compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find_map(|a| match a {
                    LegalAction::ActivateManaAbility {
                        source,
                        ability_index,
                    } if source == land => Some(ability_index),
                    _ => None,
                })
                .unwrap();
            perform_activate_mana_ability(g, A, land, i, &mut First).unwrap();
            assert!(g.stack.is_empty());
            assert!(offer(g, x).is_none());
            let y = put(g, &named("prodigal-sorcerer", "Prodigal Sorcerer"), BF);
            g.remove_summoning_sickness(y);
            activate(g, y, vec![P(B)]);
            assert!(offer(g, x).is_some());
        }
        16199 => {
            g.turn.active_player = B;
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            let x = put(g, &c.def, Hand);
            fund(g, "2r");
            play(g, x, &mut Pick::default());
            let id = g.stack.last().unwrap().object_id;
            assert!(g.current_has_card_type(id, Creature));
            assert!(!g.current_has_card_type(id, Instant));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "early" => early(c),
        "daylight" => daylight(c),
        "dead" => dead(c),
        "death" => death(c),
        "dice" => dice(c),
        "dec" => dec(c),
        _ => unreachable!(),
    }
}
