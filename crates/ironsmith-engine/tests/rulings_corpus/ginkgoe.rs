//! Giant Albatross through Glimmerpost.
use super::myriad::{act as action, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    ChooseSpec, Color, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    decisions::context::{
        BooleanContext, ColorsContext, NumberContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext,
    },
    game_loop::{
        build_target_assignments, check_and_apply_sbas, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
fn resolve(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn combat(id: ObjectId) -> CombatState {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    t
}
fn plain() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test vampire")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Vampire])
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
fn named(n: &str, r: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":r,"faces":[n]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn act(g: &mut GameState, p: PlayerId, effects: Vec<Effect>) {
    let src = g.create_object_from_definition(&plain(), p, Zone::Exile);
    resolve(g, StackEntry::ability(src, p, effects));
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn drain(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
fn unit(g: &mut GameState, p: PlayerId, power: i32, t: i32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(power, t))
        .build();
    put(g, &d, p)
}
fn stock(g: &mut GameState, n: usize) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Page")
        .card_types(vec![Land])
        .build();
    for _ in 0..n {
        g.create_object_from_definition(&d, A, Zone::Library);
    }
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g);
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    refresh(g);
}
fn sba(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn step(g: &mut GameState, upkeep: bool) -> TriggerQueue {
    g.turn.phase = if upkeep {
        Phase::Beginning
    } else {
        Phase::Ending
    };
    g.turn.step = Some(if upkeep { Step::Upkeep } else { Step::End });
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
#[derive(Default)]
struct Pick {
    last_opt: bool,
    only_a: bool,
    illegal: Option<Target>,
    num: Option<u32>,
    to: Option<Target>,
    decline: bool,
    choice: Option<ObjectId>,
    limit: Option<usize>,
    seen: Vec<Vec<ObjectId>>,
    seats: Vec<PlayerId>,
    red: bool,
    mode: Option<usize>,
    look: usize,
    other: Option<Target>,
}
impl DecisionMaker for Pick {
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        vec![(self.to.unwrap(), c.total)]
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        _: PlayerId,
        ids: &[ObjectId],
        _: &ironsmith::decisions::context::ViewCardsContext,
    ) {
        self.look = self.look.max(ids.len());
    }

    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        self.seats.push(c.player);
        vec![if self.red { Color::Red } else { Color::White }; c.count as usize]
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.seats.push(c.player);
        if self.last_opt && c.max == 1 {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
        if let Some(id) = self.choice {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.object_id == Some(id))
            {
                return vec![o.index];
            }
        }
        if let Some(i) = self.mode {
            if c.min == 0 {
                return vec![c.options.iter().filter(|o| o.legal).nth(i).unwrap().index];
            }
        }
        SelectFirstDecisionMaker.decide_options(g, c)
    }

    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if self.decline {
            0
        } else {
            self.num.unwrap_or(3).clamp(c.min, c.max)
        }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept && (!self.only_a || c.player == A)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect::<Vec<_>>();
        self.seats.push(c.player);
        self.seen.push(ids.clone());
        if let Some(id) = self.choice {
            ids.sort_by_key(|x| *x != id);
        }
        let n = self
            .limit
            .unwrap_or(if self.decline { c.min } else { 1 })
            .max(c.min)
            .min(c.max.unwrap_or(ids.len()));
        ids.truncate(n);
        ids
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.decline && c.requirements[0].min_targets == 0 {
            return vec![];
        }
        if let Some(x) = self.illegal {
            assert!(!c.requirements[0].legal_targets.contains(&x));
        }
        if let Some(t) = self.to {
            assert!(c.requirements[0].legal_targets.contains(&t));
            self.other.map_or_else(|| vec![t], |u| vec![t, u])
        } else {
            SelectFirstDecisionMaker.decide_targets(g, c)
        }
    }
}
fn pop(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn run_queue(g: &mut GameState, mut q: TriggerQueue, n: usize, to: Option<Target>) {
    assert_eq!(q.entries.len(), n);
    let mut dm = Pick {
        to,
        ..Default::default()
    };
    put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
    assert_eq!(g.stack.len(), n);
    for _ in 0..n {
        pop(g, &mut dm);
    }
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
fn stack(g: &mut GameState, mut q: TriggerQueue, n: usize, to: Option<Target>) {
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            to,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), n);
}
fn count(g: &GameState, p: PlayerId) -> usize {
    g.battlefield
        .iter()
        .filter(|&&i| g.current_controller(i) == Some(p))
        .count()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn grant(g: &mut GameState, id: ObjectId, a: StaticAbility) {
    change(g, id, Modification::AddAbility(a));
}
fn from(mut q: TriggerQueue, id: ObjectId) -> TriggerQueue {
    q.entries.retain(|x| x.source == id);
    q
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, x: u32, ts: Vec<Target>) {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    g.object_mut(id).unwrap().x_value = Some(x);
    resolve(g, StackEntry::new(id, p).with_x(x).with_targets(ts));
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> StackEntry {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p).with_targets(ts);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        p,
        Some(id),
        None,
    );
    if req.len() > 1 {
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    e
}
fn gone(g: &mut GameState, id: ObjectId) {
    g.move_object_by_effect(id, Zone::Exile).unwrap();
}
fn card(t: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Object")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(3))
        .build()
}
fn activated(g: &GameState, x: ObjectId) -> LegalAction {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .expect("activation available")
}
fn activate(g: &mut GameState, id: ObjectId, dm: &mut Pick) {
    let a = activated(g, id);
    action(g, A, a, dm).unwrap();
}
fn play(g: &mut GameState, d: &CardDefinition, dm: &mut Pick) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(x).unwrap().stable_id;
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .unwrap();
    action(g, A, a, dm).unwrap();
    g.find_object_by_stable_id(key).unwrap()
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    g.move_object_by_effect(id, BF).unwrap()
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}

fn attack(g: &mut GameState, ds: &[(ObjectId, PlayerId)]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut cs = CombatState::default();
    let mut q = TriggerQueue::new();
    let declarations = ds
        .iter()
        .map(|&(creature, p)| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(p),
            }
        })
        .collect::<Vec<_>>();
    refresh(g);
    ironsmith::apply_attacker_declarations(g, &mut cs, &mut q, &declarations).unwrap();
    g.combat = Some(cs);
    q
}
use ironsmith::static_abilities::StaticAbilityId as K;
fn castable(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
}

use Target::{Object as O, Player as T};
const GY: Zone = Zone::Graveyard;
const L: CounterType = CounterType::Loyalty;
fn declare(g: &mut GameState, attacks: &[(ObjectId, AttackTarget)]) -> (bool, TriggerQueue) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut cs = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = attacks
        .iter()
        .map(|(creature, target)| AttackerDeclaration {
            creature: *creature,
            target: target.clone(),
        })
        .collect::<Vec<_>>();
    refresh(g);
    let ok = ironsmith::apply_attacker_declarations(g, &mut cs, &mut q, &ds).is_ok()
        && cs.attackers.len() == ds.len();
    g.combat = Some(cs);
    (ok, q)
}

struct Order(usize, Vec<PlayerId>);
impl DecisionMaker for Order {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.options.len() == 2 {
            self.1.push(c.player);
            vec![c.options[self.0].index]
        } else {
            SelectFirstDecisionMaker.decide_options(g, c)
        }
    }
}

fn loyalty(g: &mut GameState, x: ObjectId, n: u32) {
    let prev = g.counter_count(x, L);
    if n > prev {
        g.add_counters(x, L, n - prev).unwrap();
    } else if prev > n {
        g.remove_counters(x, L, prev - n, None, None).unwrap();
    }
}
const H: Zone = Zone::Hand;
const LIB: Zone = Zone::Library;
fn hurt(g: &mut GameState, s: ObjectId, v: ObjectId, n: i32) {
    let p = g.current_controller(s).unwrap();
    resolve(
        g,
        StackEntry::ability(
            s,
            p,
            vec![Effect::deal_damage(n, ChooseSpec::SpecificObject(v))],
        ),
    );
}
fn stats(g: &GameState, x: ObjectId) -> (i32, i32) {
    (g.current_power(x).unwrap(), g.current_toughness(x).unwrap())
}
fn token(g: &GameState) -> ObjectId {
    *g.battlefield
        .iter()
        .rev()
        .find(|&&v| g.object(v).unwrap().kind == ironsmith::ObjectKind::Token)
        .unwrap()
}
fn base(a: i32, b: i32) -> Modification {
    Modification::SetPowerToughness {
        power: a.into(),
        toughness: b.into(),
        sublayer: ironsmith::continuous::PtSublayer::Setting,
    }
}

fn etb(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, H);
    let k = g.object(x).unwrap().stable_id;
    assert!(
        !g.move_object_with_etb_processing_with_dm(x, BF, &mut Pick::default())
            .unwrap()
            .pending
    );
    g.find_object_by_stable_id(k).unwrap()
}
fn entry(g: &GameState, s: ObjectId, i: usize, targets: Vec<Target>) -> StackEntry {
    let (a, e) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(a, b)| match b.kind {
            AbilityKind::Activated(x) => Some((a, x.effects)),
            _ => None,
        })
        .nth(i)
        .unwrap();
    let o = g.object(s).unwrap();
    StackEntry::ability(s, A, e)
        .with_ability_index(a)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(targets)
}
fn block(g: &mut GameState, x: ObjectId, b: ObjectId) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut cs = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::apply_blocker_declarations(
        g,
        &mut cs,
        &mut q,
        &[ironsmith::decision::BlockerDeclaration {
            blocker: b,
            blocking: x,
        }],
        B,
    )
    .unwrap();
    g.combat = Some(cs);
    q
}
fn untap(g: &mut GameState, p: PlayerId) {
    g.turn.active_player = p;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    ironsmith::turn::execute_untap_step(g);
}
use ironsmith::{
    ObjectFilter,
    ability::ActivatedAbilityRuntimeExt,
    special_actions::{SpecialAction, TurnFaceUpMethod, can_perform, perform},
};
const M: CounterType = CounterType::MinusOneMinusOne;
fn drawstep(g: &mut GameState) -> TriggerQueue {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Draw);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn mana(g: &mut GameState, s: ObjectId) {
    let i = g
        .current_abilities(s)
        .unwrap()
        .iter()
        .position(
            |a| matches!(&a.kind,AbilityKind::Activated(t) if t.is_runtime_mana_ability(g,s,A)),
        )
        .unwrap();
    ironsmith::special_actions::perform_activate_mana_ability(g, A, s, i, &mut Pick::default())
        .unwrap();
}
fn copy(g: &mut GameState, d: &CardDefinition, y: ObjectId) -> ObjectId {
    let h = g.create_object_from_definition(d, A, Zone::Stack);
    let k = g.object(h).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(h, A));
    pop(
        g,
        &mut Pick {
            choice: Some(y),
            ..Default::default()
        },
    );
    let x = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.current_name(x), g.current_name(y));
    x
}
fn landplay(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::PlayLand{land_id} if *land_id==x))
}
pub(super) fn run(c: &Case) {
    let mut g = game();
    let mut dm = Pick::default();
    let d = &c.def;
    match c.id {
        26582..=26584 => {
            let s = put(&mut g, d, A);
            g.add_counters(s, P, 3).unwrap(); // Survive both damage events before dying.
            let x = unit(&mut g, B, 1, 3);
            let y = unit(&mut g, B, 1, 4);
            let z = unit(&mut g, B, 1, 5);
            if c.id == 26583 {
                let a = put(&mut g, &named("Pariah", "pariah"), A);
                attach(&mut g, a, s);
                resolve(
                    &mut g,
                    StackEntry::ability(
                        x,
                        B,
                        vec![Effect::deal_damage(1, ChooseSpec::SpecificPlayer(A))],
                    ),
                );
                assert_eq!(g.damage_on(s), 1);
            } else {
                hurt(&mut g, x, s, 1);
            }
            hurt(&mut g, y, s, 1);
            assert!(pending(&mut g).entries.is_empty());
            if c.id == 26584 {
                act(
                    &mut g,
                    A,
                    vec![Effect::sacrifice(ObjectFilter::creature(), 1)],
                );
            } else {
                g.move_object_by_effect(s, GY).unwrap();
            }
            let q = drain(&mut g, s);
            stack(&mut g, q, 1, None);
            fund(&mut g, "1u");
            dm.only_a = true;
            pop(&mut g, &mut dm);
            assert!(
                !g.battlefield.contains(&x)
                    && !g.battlefield.contains(&y)
                    && g.battlefield.contains(&z)
            );
        }
        26595 => {
            let s = put(&mut g, d, A);
            fund(&mut g, "g");
            activate(&mut g, s, &mut dm);
            pop(&mut g, &mut dm);
            assert!(g.battlefield.is_empty());
            let q = step(&mut g, false);
            run_queue(&mut g, q, 1, None);
            let x = token(&g);
            assert_eq!(g.current_name(x).as_deref(), Some("Butterfly"));
            assert!(g.current_has_subtype(x, Subtype::Insect));
            assert!(g.current_has_static_ability_id(x, K::Flying));
            assert_eq!(stats(&g, x), (1, 1));
        }
        26614 => {
            for moved in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, A);
                let x = put(&mut g, &plain(), A);
                attach(&mut g, s, x);
                let k = g.object(s).unwrap().stable_id;
                g.move_object_by_effect(s, GY).unwrap();
                let y = g.find_object_by_stable_id(k).unwrap();
                let q = pending(&mut g);
                stack(&mut g, q, 1, None);
                if moved {
                    gone(&mut g, y);
                }
                pop(&mut g, &mut dm);
                assert_eq!(hand(&g, A), usize::from(!moved));
            }
        }
        26619 => {
            for decline in [true, false] {
                let mut g = game();
                let s = put(&mut g, d, A);
                let x = put(&mut g, &plain(), A);
                attach(&mut g, s, x);
                let mut q = from(attack(&mut g, &[(x, B)]), x);
                dm.to = Some(O(x));
                dm.decline = decline;
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                assert_eq!(g.stack[0].targets.len(), usize::from(!decline));
                pop(&mut g, &mut dm);
                assert_eq!(count(&g, A), if decline { 2 } else { 3 });
            }
        }
        26645..=26648 => {
            let s = put(&mut g, d, A);
            let x = unit(&mut g, B, 3, 7);
            let y = unit(&mut g, B, 3, 7);
            g.tap(x);
            g.remove_summoning_sickness(s);
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            dm.to = Some(O(x));
            dm.illegal = Some(O(y));
            activate(&mut g, s, &mut dm);
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            pop(&mut g, &mut dm);
            assert!(g.is_tapped(s));
            if c.id == 26645 {
                g.add_counters(x, M, 2).unwrap();
            }
            let q = drawstep(&mut g);
            stack(&mut g, q, 1, None);
            if c.id == 26645 {
                act(
                    &mut g,
                    A,
                    vec![Effect::untap(ChooseSpec::SpecificObject(s))],
                );
                assert!(!g.is_tapped(s));
                let mut q = pending(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                assert_eq!(g.stack.len(), 2);
                pop(&mut g, &mut dm);
                assert_eq!(g.counter_count(x, M), 0);
            }
            pop(&mut g, &mut dm);
            assert_eq!(g.counter_count(x, M), 1);
            if c.id == 26646 {
                untap(&mut g, B);
                assert!(g.is_tapped(x));
                g.turn.active_player = A;
                g.turn.turn_number += 2;
                let q = drawstep(&mut g);
                run_queue(&mut g, q, 1, None);
                assert_eq!(g.counter_count(x, M), 2);
                gone(&mut g, s);
                let q = pending(&mut g);
                run_queue(&mut g, q, 1, None);
                assert_eq!(g.counter_count(x, M), 0);
            }
        }
        26650..=26652 => {
            let s = put(&mut g, d, A);
            for p in [A, B] {
                put(&mut g, &named("Island", "island"), p);
            }
            let x = unit(&mut g, B, 2, 6);
            let y = unit(&mut g, A, 1, 4);
            grant(&mut g, y, StaticAbility::banding());
            let p = g.current_power(s).unwrap();
            if c.id != 26650 {
                hurt(&mut g, y, x, 1);
            }
            attack(&mut g, &[(s, B), (y, B)]);
            if c.id == 26651 {
                let mut t = g.combat.take().unwrap();
                ironsmith::combat_state::set_attacking_band(&g, &mut t, vec![s, y]).unwrap();
                g.combat = Some(t);
            }
            assert_eq!(g.damage_on(x), u32::from(c.id != 26650));
            let q = from(block(&mut g, if c.id == 26651 { y } else { s }, x), s);
            assert!(ironsmith::combat_state::is_blocked(
                g.combat.as_ref().unwrap(),
                s
            ));
            if c.id == 26650 {
                assert!(q.entries.is_empty());
                hurt(&mut g, y, x, 1);
                assert!(drain(&mut g, s).entries.is_empty());
                assert_eq!(g.current_power(s), Some(p));
            } else {
                run_queue(&mut g, q, 1, None);
                if c.id == 26652 {
                    gone(&mut g, x);
                }
                assert_eq!(g.current_power(s), Some(p + 2));
                assert!(g.current_has_static_ability_id(s, K::Trample));
            }
        }
        26653 | 26654 => {
            let s = put(&mut g, d, A);
            fund(&mut g, "5");
            activate(&mut g, s, &mut dm);
            dm.seats.clear();
            pop(&mut g, &mut dm);
            assert!(dm.seats.is_empty());
            if c.id == 26653 {
                change(&mut g, s, Modification::ChangeController(B));
            }
            g.turn.turn_number += 2;
            let q = step(&mut g, true);
            stack(&mut g, q, 1, None);
            assert_eq!(g.stack[0].controller, A);
            pop(&mut g, &mut dm);
            assert!(dm.seats.contains(&A) && !dm.seats.contains(&B));
        }
        26656 => {
            for any in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, A);
                if any {
                    unit(&mut g, B, 3, 3);
                }
                let mut q = from(attack(&mut g, &[(s, B)]), s);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                assert_eq!(g.stack.len(), usize::from(any));
                if any {
                    pop(&mut g, &mut dm);
                }
                assert_eq!(count(&g, A), if any { 2 } else { 1 });
            }
        }
        26662 => {
            let s = put(&mut g, d, A);
            let x = unit(&mut g, B, 2, 3);
            g.remove_summoning_sickness(s);
            g.remove_summoning_sickness(x);
            g.turn.active_player = B;
            assert!(declare(&mut g, &[(x, AttackTarget::Player(A))]).0);
            g.turn.priority_player = Some(A);
            fund(&mut g, "1rg");
            dm.to = Some(O(x));
            activate(&mut g, s, &mut dm);
            g.move_object_by_effect(s, GY).unwrap();
            pop(&mut g, &mut dm);
            assert_eq!(g.exile.len(), 1);
            assert!(!g.battlefield.contains(&x));
        }
        26664 => {
            for own in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, if own { A } else { B });
                if !own {
                    g.next_turn();
                }
                g.remove_summoning_sickness(s);
                assert!(
                    declare(
                        &mut g,
                        &[(s, AttackTarget::Player(if own { B } else { A }))]
                    )
                    .0
                );
                if own {
                    g.next_turn();
                } else {
                    g.set_current_controller(s, A).unwrap();
                }
                g.next_turn();
                g.untap(s);
                g.remove_summoning_sickness(s);
                assert_eq!(declare(&mut g, &[(s, AttackTarget::Player(B))]).0, !own);
            }
        }
        26665 => {
            for n in [2, 3] {
                let mut g = game();
                let x = put(&mut g, &named("Experiment One", "experiment-one"), A);
                g.add_counters(x, P, n).unwrap();
                fund(&mut g, "3u");
                let s = enter(&mut g, d);
                let q = drain(&mut g, s);
                run_queue(&mut g, q, 1, None);
                let y = token(&g);
                assert_eq!(stats(&g, y), (4, 5));
                assert_eq!(drain(&mut g, x).entries.len(), usize::from(n == 2));
            }
        }
        26673 => {
            let s = put(&mut g, d, A);
            let x = unit(&mut g, A, 1, 1);
            let y = unit(&mut g, B, 2, 3);
            attach(&mut g, s, x);
            let q = from(damage_step(&mut g, blocked(x, y)), s);
            sba(&mut g);
            assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
            run_queue(&mut g, q, 1, None);
            assert!(g.current_has_subtype(token(&g), Subtype::Food));
        }
        26677 => {
            cast(&mut g, d, A, 0, vec![]);
            let x = token(&g);
            act(
                &mut g,
                A,
                vec![Effect::create_token_copy(ChooseSpec::SpecificObject(x))],
            );
            let y = token(&g);
            assert_ne!(x, y);
            let q = step(&mut g, false);
            run_queue(&mut g, q, 1, None);
            assert!(!g.battlefield.contains(&x) && g.battlefield.contains(&y));
        }
        26699 => {
            let s = put(&mut g, d, A);
            loyalty(&mut g, s, 4);
            let x = put(&mut g, &plain(), A);
            dm.to = Some(O(x));
            activate(&mut g, s, &mut dm);
            for last in [false, true] {
                let mut h = g.clone();
                dm.last_opt = last;
                pop(&mut h, &mut dm);
                assert!(h.current_has_static_ability_id(
                    x,
                    if last {
                        K::Indestructible
                    } else {
                        K::Vigilance
                    }
                ));
            }
        }
        26709 => {
            let s = put(&mut g, d, A);
            loyalty(&mut g, s, 6);
            let h = put(&mut g, &named("Hero of Bladehold", "hero-of-bladehold"), B);
            let e = entry(&g, s, 0, vec![T(B)]);
            resolve(&mut g, e);
            g.next_turn();
            g.remove_summoning_sickness(h);
            assert!(!declare(&mut g.clone(), &[(h, AttackTarget::Player(A))]).0);
            let (ok, q) = declare(&mut g, &[(h, AttackTarget::Planeswalker(s))]);
            assert!(ok);
            run_queue(&mut g, q, 2, None);
            let t = g.combat.as_ref().unwrap();
            assert_eq!(t.attackers.len(), 3);
            assert!(
                t.attackers
                    .iter()
                    .any(|a| a.creature != h && a.target == AttackTarget::Player(A))
            );
        }
        26719 => {
            let s = put(&mut g, d, A);
            let x = etb(&mut g, &named("Diregraf Ghoul", "diregraf-ghoul"), B);
            assert!(g.is_tapped(x));
            assert!(drain(&mut g, s).entries.is_empty());
            act(
                &mut g,
                B,
                vec![Effect::untap(ChooseSpec::SpecificObject(x))],
            );
            assert!(!g.is_tapped(x));
            act(&mut g, B, vec![Effect::tap(ChooseSpec::SpecificObject(x))]);
            assert!(g.is_tapped(x));
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 1, None);
            assert_eq!(g.counter_count(s, P), 1);
        }
        26771..=26774 => {
            let s = put(&mut g, d, A);
            assert!(g.set_face_down(s));
            let fuel = unit(&mut g, A, 1, 1);
            let host = if c.id == 26771 {
                None
            } else {
                let x = unit(&mut g, B, 1, 5);
                if c.id == 26773 {
                    grant(&mut g, x, StaticAbility::shroud());
                }
                Some(x)
            };
            if c.id == 26774 {
                unit(&mut g, A, 2, 2);
            }
            dm.choice = host;
            let a = SpecialAction::TurnFaceUp {
                permanent_id: s,
                method: TurnFaceUpMethod::TurnFaceUpAbility,
            };
            perform(a.clone(), &mut g, A, &mut dm).unwrap();
            assert!(g.stack.is_empty());
            assert!(!g.battlefield.contains(&fuel));
            if let Some(x) = host {
                assert_eq!(
                    g.object(s).unwrap().attached_to,
                    Some(AttachmentTarget::Object(x))
                );
                assert!(g.current_has_static_ability_id(x, K::Deathtouch));
                assert!(g.current_has_static_ability_id(x, K::Indestructible));
                assert!(can_perform(&a, &g, A, &mut dm).is_err());
                if c.id == 26774 {
                    assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
                }
            } else {
                sba(&mut g);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
            }
        }
        26789 => {
            stock(&mut g, 2);
            let x = enter(&mut g, &named("Elvish Visionary", "elvish-visionary"));
            let q = drain(&mut g, x);
            stack(&mut g, q, 1, None);
            cast(&mut g, d, A, 0, vec![O(x)]);
            assert_eq!(stats(&g, x), (3, 3));
            pop(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 1);
        }
        26797 => {
            let x = put(&mut g, &plain(), A);
            let y = unit(&mut g, A, 2, 2);
            grant(&mut g, y, StaticAbility::shroud());
            let s = g.create_object_from_definition(d, A, Zone::Stack);
            let mut paid = ironsmith::OptionalCostsPaid::from_costs(&d.optional_costs);
            paid.pay_times(0, 1);
            g.object_mut(s).unwrap().optional_costs_paid = paid.clone();
            let mut e = StackEntry::new(s, A).with_targets(vec![O(x)]);
            e.optional_costs_paid = paid;
            g.create_object_from_definition(d, A, LIB);
            resolve(&mut g, e);
            let q = pending(&mut g);
            stack(&mut g, q, 1, None);
            assert!(g.stack[0].targets.is_empty());
            dm.choice = Some(y);
            pop(&mut g, &mut dm);
            assert_eq!(stats(&g, x), (8, 8));
            assert_eq!(stats(&g, y), (8, 8));
        }
        26809 => {
            let s = put(&mut g, d, A);
            let x = put(
                &mut g,
                &named("Student of Warfare", "student-of-warfare"),
                A,
            );
            fund(&mut g, "1");
            dm.to = Some(O(x));
            activate(&mut g, s, &mut dm);
            pop(&mut g, &mut dm);
            g.add_counters(x, CounterType::Level, 2).unwrap();
            refresh(&mut g);
            assert_eq!(stats(&g, x), (7, 7));
            assert!(g.current_has_static_ability_id(x, K::FirstStrike));
        }
        26815 | 26823 | 27119 => {
            let land = c.id != 26823;
            let y = if land {
                let x = put(&mut g, &named("Forest", "forest"), A);
                change(&mut g, x, Modification::AddCardTypes(vec![Creature]));
                change(&mut g, x, base(3, 3));
                x
            } else {
                put(&mut g, &plain(), A)
            };
            let x = copy(&mut g, d, y);
            if land {
                assert!(!g.current_is_creature(x));
            }
            if c.id == 27119 {
                change(&mut g, x, Modification::AddCardTypes(vec![Creature]));
                change(&mut g, x, base(2, 2));
                for t in [Subtype::Shapeshifter, Subtype::Rogue] {
                    assert!(!g.current_has_subtype(x, t));
                }
            } else {
                if !land {
                    g.add_counters(x, P, 1).unwrap();
                }
                for n in [2, 4] {
                    fund(&mut g, if n == 2 { "2" } else { "4" });
                    dm.num = Some(n);
                    activate(&mut g, x, &mut dm);
                    pop(&mut g, &mut dm);
                    ironsmith::turn::execute_cleanup_step(&mut g);
                    refresh(&mut g);
                    if land {
                        assert!(!g.current_is_creature(x));
                    } else {
                        assert_eq!(stats(&g, x), (n as i32 + 1, n as i32 + 1));
                    }
                }
            }
        }
        26838 | 26839 => {
            for n in if c.id == 26838 { vec![3, 4] } else { vec![4] } {
                let mut g = game();
                let s = put(&mut g, d, A);
                let double = c.id == 26839;
                if double {
                    put(&mut g, &named("Mana Reflection", "mana-reflection"), A);
                }
                stock(&mut g, 4);
                g.remove_summoning_sickness(s);
                refresh(&mut g);
                mana(&mut g, s);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if double { 2 } else { 1 }
                );
                fund(
                    &mut g,
                    if double {
                        "4"
                    } else if n == 3 {
                        "3g"
                    } else {
                        "4g"
                    },
                );
                dm.num = Some(n);
                play(
                    &mut g,
                    &named("Primordial Hydra", "primordial-hydra"),
                    &mut dm,
                );
                assert_eq!(g.stack[0].x_value, Some(n));
                let expected = if double { 2 } else { usize::from(n == 4) };
                assert_eq!(g.stack.len(), 1 + expected);
                for _ in 0..expected {
                    pop(&mut g, &mut dm);
                }
                assert_eq!(hand(&g, A), expected);
            }
        }
        26846 => {
            for p in [A, B] {
                let mut g = game();
                let x = unit(&mut g, p, 2, 3);
                cast(&mut g, d, A, 0, vec![O(x)]);
                let y = token(&g);
                assert!(g.current_has_subtype(y, Subtype::Gold));
                assert_eq!(g.current_controller(y), Some(A));
            }
        }
        26867 | 26868 => {
            let equip = if c.id == 26867 {
                named("Bard's Bow", "bard-s-bow")
            } else {
                named("Bonesplitter", "bonesplitter")
            };
            stock(&mut g, 5);
            g.create_object_from_definition(&equip, A, LIB);
            let s = enter(&mut g, d);
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 1, None);
            let a = g.battlefield[1];
            let mut q = pending(&mut g);
            if c.id == 26868 {
                grant(
                    &mut g,
                    s,
                    StaticAbility::protection(ironsmith::ability::ProtectionFrom::CardType(
                        Artifact,
                    )),
                );
                run_queue(&mut g, q, 1, None);
                assert_eq!(g.object(a).unwrap().attached_to, None);
            } else {
                assert_eq!(q.entries.len(), 2);
                q.entries.sort_by_key(|e| e.source == s);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                if g.stack.last().unwrap().object_id != s {
                    g.stack.swap(0, 1);
                }
                pop(&mut g, &mut dm);
                assert_eq!(
                    g.object(a).unwrap().attached_to,
                    Some(AttachmentTarget::Object(s))
                );
                pop(&mut g, &mut dm);
                assert_eq!(
                    g.object(a).unwrap().attached_to,
                    Some(AttachmentTarget::Object(token(&g)))
                );
            }
        }
        26870 => {
            let s = put(&mut g, d, A);
            let x = put(&mut g, &plain(), A);
            let k = g.object(x).unwrap().stable_id;
            let a = put(&mut g, &named("Holy Strength", "holy-strength"), A);
            let eq = put(&mut g, &named("Bonesplitter", "bonesplitter"), A);
            attach(&mut g, a, x);
            attach(&mut g, eq, x);
            g.add_counters(x, P, 3).unwrap();
            g.remove_summoning_sickness(s);
            fund(&mut g, "2");
            dm.to = Some(O(x));
            activate(&mut g, s, &mut dm);
            pop(&mut g, &mut dm);
            sba(&mut g);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert_ne!(x, y);
            assert!(g.battlefield.contains(&y) && !g.battlefield.contains(&a));
            assert_eq!(g.object(eq).unwrap().attached_to, None);
            assert_eq!(g.counter_count(y, P), 0);
        }
        26885 => {
            let s = put(&mut g, d, A);
            let x = unit(&mut g, B, 1, 8);
            for n in 1..=3 {
                let y = unit(&mut g, A, 1, 1);
                g.move_object_by_effect(y, GY).unwrap();
                let q = drain(&mut g, s);
                stack(&mut g, q, 1, None);
                assert!(g.stack[0].targets.is_empty());
                pop(&mut g, &mut dm);
                let q = drain(&mut g, s);
                stack(&mut g, q, usize::from(n == 3), Some(O(x)));
            }
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            assert_eq!(g.damage_on(x), 0);
            pop(&mut g, &mut dm);
            assert!(g.damage_on(x) > 0);
        }
        26886 => {
            let s = put(&mut g, d, A);
            g.set_monarch(Some(A)).unwrap();
            let q = from(step(&mut g, true), s);
            run_queue(&mut g, q, 1, None);
            let x = token(&g);
            assert_eq!(g.current_name(x).as_deref(), Some("Gingerbrute"));
            assert!(
                g.current_has_subtype(x, Subtype::Food) && g.current_has_subtype(x, Subtype::Golem)
            );
            assert!(g.current_has_static_ability_id(x, K::Haste));
            fund(&mut g, "2");
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
                .last()
                .unwrap();
            action(&mut g, A, a, &mut dm).unwrap();
            pop(&mut g, &mut dm);
            assert_eq!(life(&g, A), 23);
        }
        26950 => {
            put(&mut g, d, A);
            let x = unit(&mut g, B, 1, 6);
            let y = unit(&mut g, B, 1, 6);
            hurt(&mut g, x, y, 2);
            resolve(
                &mut g,
                StackEntry::ability(
                    x,
                    B,
                    vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(B))],
                ),
            );
            assert_eq!((life(&g, B), g.damage_on(y)), (16, 4));
        }
        26952 => {
            let mut out = vec![];
            for i in [0, 1] {
                let mut g = game();
                put(&mut g, d, A);
                put(
                    &mut g,
                    &named("Ghosts of the Innocent", "ghosts-of-the-innocent"),
                    A,
                );
                let x = unit(&mut g, A, 1, 2);
                let mut picker = Order(i, vec![]);
                g.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![Effect::deal_damage(3, ChooseSpec::SpecificPlayer(B))],
                ));
                resolve_stack_entry_with(&mut g, &mut picker)
                    .unwrap()
                    .expect_complete();
                assert_eq!(picker.1, vec![B]);
                out.push(life(&g, B));
            }
            out.sort();
            assert_eq!(out, vec![17, 18]);
        }
        26953 => {
            let b = named("Bruna, the Fading Light", "bruna-the-fading-light");
            let r = named(
                "Brisela, Voice of Nightmares",
                "brisela-voice-of-nightmares",
            );
            for card in [d, &b, &r] {
                g.register_linked_face_definition(card);
            }
            let s = put(&mut g, d, A);
            let y = put(&mut g, &b, A);
            g.set_as_commander(s, A);
            let q = from(step(&mut g, false), s);
            run_queue(&mut g, q, 1, None);
            assert_eq!(count(&g, A), 1);
            let z = g.battlefield[0];
            assert!(g.is_commander(z));
            g.move_object_by_effect(z, GY).unwrap();
            ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut dm).unwrap();
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            let left = g.player(A).unwrap().graveyard[0];
            assert_eq!(
                g.current_name(left).as_deref(),
                Some("Bruna, the Fading Light")
            );
            assert!(!g.battlefield.contains(&y));
        }
        26978 => {
            for n in [0, 2] {
                let mut g = game();
                let x = put(&mut g, &plain(), A);
                if n > 0 {
                    g.add_counters(x, P, n).unwrap();
                }
                stock(&mut g, 4);
                let e = spell(&mut g, &c.faces[1], A, vec![O(x)]);
                resolve(&mut g, e);
                assert_eq!(g.counter_count(x, P), 0);
                assert_eq!(hand(&g, A), n as usize);
            }
        }
        26987 | 26988 => {
            for i in 0..if c.id == 26987 { 3 } else { 2 } {
                let mut g = game();
                let s = put(&mut g, d, A);
                let land = c.id == 26987;
                if land && i == 1 {
                    g.turn.active_player = B;
                }
                if land && i == 2 {
                    g.player_mut(A).unwrap().lands_played_this_turn = 1;
                }
                let obj = if land {
                    named("Forest", "forest")
                } else {
                    named("Grizzly Bears", "grizzly-bears")
                };
                let x = g.create_object_from_definition(&obj, B, LIB);
                let k = g.object(x).unwrap().stable_id;
                g.create_object_from_definition(&plain(), A, H);
                fund(&mut g, "4bbb");
                dm.num = Some(1);
                dm.to = Some(T(B));
                activate(&mut g, s, &mut dm);
                dm.decline = !land && i == 1;
                pop(&mut g, &mut dm);
                let v = g.find_object_by_stable_id(k).unwrap();
                if i == 0 {
                    if land {
                        assert!(g.battlefield.contains(&v));
                    } else {
                        assert_eq!(g.stack[0].object_id, v);
                    }
                } else {
                    assert!(g.exile.contains(&v));
                    if !land {
                        fund(&mut g, "1g");
                        assert!(!castable(&g, v));
                    }
                }
            }
        }
        26989 => {
            for n in 2..=4 {
                let mut g = game();
                let s = put(&mut g, d, A);
                let x = g.create_object_from_definition(&plain(), A, GY);
                for _ in 1..n {
                    g.create_object_from_definition(&plain(), A, GY);
                }
                let q = from(step(&mut g, true), s);
                stack(&mut g, q, usize::from(n >= 3), None);
                if n >= 3 {
                    gone(&mut g, x);
                    pop(&mut g, &mut dm);
                }
                assert_eq!(g.counter_count(s, P), u32::from(n == 4));
            }
        }
        27027 | 27030 => {
            let s = put(&mut g, d, A);
            let x = put(&mut g, &plain(), A);
            let a = if c.id == 27027 {
                let a = put(&mut g, &named("Bonesplitter", "bonesplitter"), A);
                attach(&mut g, a, x);
                a
            } else {
                put(&mut g, &named("Ornithopter", "ornithopter"), A)
            };
            stock(&mut g, 4);
            g.remove_summoning_sickness(s);
            dm.choice = Some(a);
            dm.num = Some(1);
            activate(&mut g, s, &mut dm);
            assert!(g.is_tapped(a));
            pop(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 1);
            assert_eq!(g.current_power(x), Some(if c.id == 27027 { 4 } else { 2 }));
        }
        27031 | 27032 => {
            let s = g.create_object_from_definition(d, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, A));
            dm.last_opt = true;
            pop(&mut g, &mut dm);
            let land = named("Tranquil Thicket", "tranquil-thicket");
            let x = g.create_object_from_definition(&land, A, GY);
            assert!(landplay(&g, x));
            if c.id == 27031 {
                fund(&mut g, "g");
                let y = g.create_object_from_definition(&land, A, H);
                for v in [x, y] {
                    assert_eq!(
                        ironsmith::compute_legal_actions(&g, A).unwrap().iter().any(
                            |a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==v)
                        ),
                        v == y
                    );
                }
            } else {
                g.player_mut(A).unwrap().lands_played_this_turn = 1;
                assert!(!landplay(&g, x));
                g.player_mut(A).unwrap().lands_played_this_turn = 0;
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                assert!(!landplay(&g, x));
            }
        }
        27065 => {
            let s = put(&mut g, d, A);
            let x = unit(&mut g, A, 2, 2);
            attach(&mut g, s, x);
            put(
                &mut g,
                &named("Sphere of Resistance", "sphere-of-resistance"),
                A,
            );
            fund(&mut g, "u");
            let id = play(&mut g, &named("Think Twice", "think-twice"), &mut dm);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object(g.object(id).unwrap(), &g)
                    .mana_value(),
                2
            );
        }
        27076 => {
            let x = put(&mut g, &named("Grizzly Bears", "grizzly-bears"), A);
            let e = spell(&mut g, &named("Doom Blade", "doom-blade"), B, vec![O(x)]);
            let id = e.object_id;
            g.push_to_stack(e);
            let e = spell(&mut g, d, A, vec![O(id)]);
            g.push_to_stack(e);
            resolve_stack_entry_with(&mut g, &mut Dye(0))
                .unwrap()
                .expect_complete();
            pop(&mut g, &mut dm);
            assert!(g.battlefield.contains(&x));
        }
        27083 => {
            let land = put(&mut g, &card(Land), A);
            let x = g.create_object_from_definition(d, A, H);
            fund(&mut g, "2");
            dm.to = Some(O(land));
            activate(&mut g, x, &mut dm);
            pop(&mut g, &mut dm);
            let exile = g.exile[0];
            g.move_object_by_effect(exile, GY).unwrap();
            refresh(&mut g);
            mana(&mut g, land);
            let m = &g.player(A).unwrap().mana_pool;
            assert_eq!(m.blue + m.red + m.black, 1);
        }
        27096 => {
            let s = put(&mut g, d, A);
            let q = from(damage_step(&mut g, combat(s)), s);
            run_queue(&mut g, q, 1, None);
            let start = life(&g, B);
            for pay in [false, true] {
                let mut h = g.clone();
                let a = SpecialAction::PayDelayedTrigger {
                    delayed_trigger_index: 0,
                };
                h.turn.priority_player = Some(B);
                h.player_mut(B)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Colorless, 4);
                if pay {
                    perform(a.clone(), &mut h, B, &mut dm).unwrap();
                    assert!(h.stack.is_empty());
                    assert!(can_perform(&a, &h, B, &mut dm).is_err());
                }
                h.turn.active_player = B;
                h.turn.turn_number += 1;
                let q = drawstep(&mut h);
                run_queue(&mut h, q, usize::from(!pay), None);
                assert_eq!(life(&h, B), if pay { start } else { start - 2 });
            }
        }
        27158 => {
            let s = put(&mut g, d, A);
            let x = put(&mut g, &named("Hero of Bladehold", "hero-of-bladehold"), A);
            let q = attack(&mut g, &[(x, B)]);
            assert_eq!(q.entries.iter().filter(|t| t.source == s).count(), 1);
            run_queue(&mut g, q, 3, None);
            assert_eq!(g.counter_count(x, P), 1);
            assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 3);
            assert!(drain(&mut g, s).entries.is_empty());
        }
        27180 => {
            let s = put(&mut g, d, B);
            fund(&mut g, "r");
            dm.to = Some(T(B));
            play(&mut g, &named("Lightning Bolt", "lightning-bolt"), &mut dm);
            assert_eq!(g.stack.last().unwrap().object_id, s);
            g.add_counters(s, P, 3).unwrap();
            let p = g.current_power(s).unwrap();
            gone(&mut g, s);
            pop(&mut g, &mut dm);
            assert_eq!(life(&g, A), 20 - p);
        }
        27194 => {
            let source = put(&mut g, &named("Prodigal Sorcerer", "prodigal-sorcerer"), B);
            g.remove_summoning_sickness(source);
            let own = g.create_object_from_definition(&card(Artifact), A, Zone::Stack);
            let their = g.create_object_from_definition(&named("Opt", "opt"), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(own, A));
            g.push_to_stack(StackEntry::new(their, B));
            g.turn.priority_player = Some(B);
            let a = ironsmith::compute_legal_actions(&g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source:id,..}if *id==source))
                .unwrap();
            dm.to = Some(T(A));
            action(&mut g, B, a, &mut dm).unwrap();
            assert_eq!(g.stack.len(), 3);
            g.turn.priority_player = Some(A);
            cast(&mut g, d, A, 0, vec![]);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, own);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.current_has_subtype(x, Subtype::Faerie))
                    .count(),
                2
            );
            resolve(
                &mut g,
                StackEntry::ability(source, B, vec![Effect::gain_life(3)]),
            );
            assert_eq!(life(&g, B), 23);
        }
        27219 => {
            let x = unit(&mut g, B, 1, 2);
            let y = unit(&mut g, B, 1, 2);
            g.tap(x);
            fund(&mut g, "2u");
            dm.to = Some(O(x));
            dm.illegal = Some(O(y));
            play(&mut g, d, &mut dm);
            pop(&mut g, &mut dm);
            untap(&mut g, B);
            assert!(g.is_tapped(x));
        }
        27225 => {
            let x = put(&mut g, &plain(), A);
            let y = unit(&mut g, A, 2, 3);
            grant(&mut g, y, StaticAbility::shroud());
            let aura = put(&mut g, &named("Holy Strength", "holy-strength"), B);
            let k = g.object(aura).unwrap().stable_id;
            attach(&mut g, aura, x);
            let s = enter(&mut g, d);
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 1, Some(O(aura)));
            let q = step(&mut g, false);
            stack(&mut g, q, 1, None);
            dm.choice = Some(y);
            pop(&mut g, &mut dm);
            let z = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(
                g.object(z).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            );
            assert!(dm.seats.contains(&B));
        }
        27227 => {
            put(&mut g, d, A);
            let s = enter(&mut g, d);
            let q = drain(&mut g, s);
            stack(&mut g, q, 1, None);
            put(&mut g, &named("Cloudpost", "cloudpost"), B);
            pop(&mut g, &mut dm);
            assert_eq!(life(&g, A), 23);
        }
        _ => unreachable!(),
    }
}
struct Dye(usize);
impl DecisionMaker for Dye {
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        let mut out = vec![];
        for _ in 0..c.count {
            out.push(if self.0 == 0 {
                Color::Black
            } else {
                Color::Green
            });
            self.0 += 1;
        }
        out
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let name = if self.0 == 0 { "black" } else { "green" };
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.eq_ignore_ascii_case(name))
        {
            self.0 += 1;
            vec![o.index]
        } else {
            SelectFirstDecisionMaker.decide_options(g, c)
        }
    }
}
