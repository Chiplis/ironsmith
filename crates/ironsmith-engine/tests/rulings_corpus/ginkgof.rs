//! Glimpse through God-Eternal Bontu and Ghostly Flame.
use super::myriad::{act as action, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    ChooseSpec, Color, CombatState, DecisionMaker, Effect, LegalAction, StackEntry,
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
            if c.min == 0 || c.options.len() > i {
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

const H: Zone = Zone::Hand;
const LIB: Zone = Zone::Library;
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
use ironsmith::{ObjectFilter, ability::ActivatedAbilityRuntimeExt};
fn table(team: bool) -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    if team {
        g.enable_two_headed_giant(vec![vec![A, B], vec![C, PlayerId(3)]])
            .unwrap();
    }
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn ty(t: Subtype, a: i32, b: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Example")
        .card_types(vec![Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(a, b))
        .build()
}
fn typed(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    put(g, &ty(t, 2, 7), p)
}
struct Window(bool);
impl DecisionMaker for Window {
    fn decide_targets(&mut self, g: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        assert!(g.has_library_top_announcement());
        assert!(!g.static_library_top_visible_during_announcements(A));
        assert!(g.static_library_top_visible_during_announcements(B));
        self.0 = true;
        ctx.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().take(r.min_targets).copied())
            .collect()
    }
}
const C: PlayerId = PlayerId(2);
use ironsmith::grant_registry::{GrantSource, PlayFromConstraints};
use ironsmith_core::CoinFace::{Heads, Tails};
fn legal(g: &GameState, s: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
}
fn blocks(g: &mut GameState, s: ObjectId, ids: &[ObjectId]) -> (bool, TriggerQueue) {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut co = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    let ds = ids
        .iter()
        .map(|&blocker| ironsmith::decision::BlockerDeclaration {
            blocker,
            blocking: s,
        })
        .collect::<Vec<_>>();
    let ok = ironsmith::game_loop::apply_blocker_declarations(g, &mut co, &mut q, &ds, B).is_ok();
    g.combat = Some(co);
    (ok, q)
}
fn hit(g: &mut GameState, s: ObjectId, p: PlayerId, n: i32) {
    resolve(
        g,
        StackEntry::ability(
            s,
            A,
            vec![Effect::deal_damage(n, ChooseSpec::SpecificPlayer(p))],
        ),
    );
}
fn instant(g: &mut GameState, id: ObjectId, dm: &mut Pick) {
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .unwrap();
    action(g, A, a, dm).unwrap();
}
fn counters(g: &GameState, n: usize) {
    assert_eq!(
        g.battlefield
            .iter()
            .filter(|&&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
            .count(),
        n
    );
}
pub(super) fn run(c: &Case) {
    let mut g = game();
    let d = &c.def;
    let mut dm = Pick::default();
    match c.id {
        26530 => {
            let s = put(&mut g, d, A);
            let x = put(&mut g, &named("Goblin Piker", "goblin-piker"), A);
            refresh(&mut g);
            let snap = ironsmith::UnifiedObjectSnapshot::from_object(g.object(x).unwrap(), &g);
            hit(&mut g, x, B, 2);
            assert_eq!(life(&g, B), 18);
            assert!(g.damage_source_color_snapshot(x, Some(&snap)).is_some());
            assert_eq!(g.current_colors(x), Some(ironsmith::ColorSet::RED));
            gone(&mut g, s);
            refresh(&mut g);
            assert!(g.damage_source_color_snapshot(x, Some(&snap)).is_none());
            assert_eq!(g.current_colors(x), Some(ironsmith::ColorSet::RED));
        }
        27237 => {
            let x = put(
                &mut g,
                &named("Isamaru, Hound of Konda", "isamaru-hound-of-konda"),
                A,
            );
            g.set_as_commander(x, A);
            let k = g.object(x).unwrap().stable_id;
            stock(&mut g, 2);
            let e = spell(&mut g, d, A, vec![]);
            g.push_to_stack(e);
            pop(&mut g, &mut dm);
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                Zone::Command
            );
            assert_eq!(count(&g, A), 1);
            assert!(g.current_has_card_type(g.battlefield[0], Land));
        }
        27239 => {
            let x = put(&mut g, &plain(), A);
            let a = put(&mut g, &named("Holy Strength", "holy-strength"), A);
            attach(&mut g, a, x);
            let xk = g.object(x).unwrap().stable_id;
            let ak = g.object(a).unwrap().stable_id;
            cast(&mut g, d, A, 0, vec![]);
            let y = g.find_object_by_stable_id(xk).unwrap();
            let b = g.find_object_by_stable_id(ak).unwrap();
            assert_ne!(x, y);
            assert_ne!(a, b);
            assert_eq!(
                g.object(b).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            );
            assert_eq!(stats(&g, y), (3, 8));
        }
        27259 => {
            for _ in 0..3 {
                g.create_object_from_definition(&named("Grizzly Bears", "grizzly-bears"), A, LIB);
            }
            cast(&mut g, d, A, 0, vec![]);
            assert_eq!(g.exile.len(), 3);
            fund(&mut g, "1g");
            let id = g.exile[0];
            instant(&mut g, id, &mut dm);
            pop(&mut g, &mut dm);
            let bear = g.battlefield[0];
            let q = step(&mut g, false);
            run_queue(&mut g, q, 1, None);
            assert!(g.battlefield.contains(&bear) && g.exile.is_empty());
            assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
            counters(&g, 2);
        }
        27281 => {
            let s = enter(&mut g, d);
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 1, None);
            assert_eq!(g.player(A).unwrap().counter_count(CounterType::Energy), 1);
            let q = from(attack(&mut g, &[(s, B)]), s);
            run_queue(&mut g, q, 1, None);
            assert_eq!(g.player(A).unwrap().counter_count(CounterType::Energy), 2);
        }
        27307 => {
            g.player_mut(B).unwrap().poison_counters = 3;
            let x = g.create_object_from_definition(&plain(), A, GY);
            let s = put(&mut g, d, A);
            g.move_object_by_effect(s, GY).unwrap();
            let q = pending(&mut g);
            stack(&mut g, q, 1, None);
            assert!(g.stack[0].targets.is_empty());
            pop(&mut g, &mut dm);
            let q = pending(&mut g);
            stack(&mut g, q, 1, Some(O(x)));
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            assert_eq!(hand(&g, A), 0);
            pop(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 1);
        }
        27311 => {
            for n in [1, 2] {
                let mut g = game();
                let x = unit(&mut g, A, 3, 5);
                for _ in 0..n {
                    let s = put(&mut g, d, A);
                    attach(&mut g, s, x);
                }
                damage_step(&mut g, combat(x));
                assert_eq!(life(&g, B), 20);
                assert_eq!(g.player(B).unwrap().poison_counters, 3);
            }
        }
        27356..=27358 => {
            put(&mut g, d, B);
            if c.id == 27357 {
                let s = put(&mut g, &named("Sacred Mesa", "sacred-mesa"), A);
                fund(&mut g, "3w");
                assert!(!legal(&g, s));
                fund(&mut g, "1");
                activate(&mut g, s, &mut dm);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                pop(&mut g, &mut dm);
                counters(&g, 1);
            } else {
                if c.id == 27358 {
                    put(&mut g, &named("Helm of Awakening", "helm-of-awakening"), A);
                }
                let x = g.create_object_from_definition(
                    &named("Isamaru, Hound of Konda", "isamaru-hound-of-konda"),
                    A,
                    H,
                );
                fund(&mut g, if c.id == 27358 { "1w" } else { "2w" });
                assert!(!castable(&g, x));
                fund(&mut g, "1");
                instant(&mut g, x, &mut dm);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                assert_eq!(g.stack.len(), 1);
            }
        }
        27361 => {
            let s = put(&mut g, d, A);
            let x = unit(&mut g, B, 1, 2);
            attack(&mut g, &[(s, B)]);
            let q = from(block(&mut g, s, x), s);
            stack(&mut g, q, 1, None);
            gone(&mut g, x);
            pop(&mut g, &mut dm);
            assert_eq!((life(&g, A), life(&g, B)), (22, 18));
        }
        27371 => {
            let s = put(&mut g, d, A);
            let x = unit(&mut g, B, 1, 3);
            let y = unit(&mut g, B, 1, 4);
            stock(&mut g, 2);
            act(&mut g, A, vec![Effect::scry(1)]);
            let mut q = drain(&mut g, s);
            dm.mode = Some(0);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            pop(&mut g, &mut dm);
            attack(&mut g, &[(s, B)]);
            for (ids, expected) in [(vec![], false), (vec![x], true), (vec![x, y], true)] {
                assert_eq!(blocks(&mut g.clone(), s, &ids).0, expected);
            }
        }
        27377 => {
            cast(&mut g, d, A, 0, vec![]);
            assert!(g.turn_store.end_turn_procedure_pending);
            let mut runner = ironsmith::TurnRunner::from_state_for_sync(
                ironsmith::TurnRunnerState::FirstMainPriority,
            );
            runner.advance(&mut g, &mut TriggerQueue::new()).unwrap();
            assert_eq!(g.turn.step, Some(Step::Cleanup));
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.next_turn();
            assert!(step(&mut g, false).entries.is_empty());
            g.next_turn();
            let q = step(&mut g, false);
            stack(&mut g, q, 1, None);
            let t = g.stack[0].target_id();
            // Use the announced stack-ability assignment, including the
            // trigger's stack identity even though its source left play.
            let stifle = g.create_object_from_definition(&named("Stifle", "stifle"), B, Zone::Hand);
            g.turn.priority_player = Some(B);
            g.player_mut(B).unwrap().mana_pool.add(ironsmith::ManaSymbol::Blue, 1);
            let counter = ironsmith::compute_legal_actions(&g, B).unwrap().into_iter()
                .find(|a| matches!(a, LegalAction::CastSpell { spell_id, .. } if *spell_id == stifle))
                .expect("Stifle must be able to target the delayed trigger");
            action(&mut g, B, counter, &mut Pick { to: Some(O(t)), ..Default::default() }).unwrap();
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].targets, [O(t)]);
            pop(&mut g, &mut Pick::default());
            assert!(g.stack.is_empty());
            g.next_turn();
            g.next_turn();
            assert!(step(&mut g, false).entries.is_empty());
            assert!(!g.player(A).unwrap().has_lost);
        }
        27379 => {
            let s = put(&mut g, &named("Multani's Presence", "multani-s-presence"), A);
            stock(&mut g, 2);
            let x = g.create_object_from_definition(&plain(), A, Zone::Stack);
            let k = g.object(x).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(x, A));
            // Resolve with a trigger queue in two independent branches. A
            // pending end-turn procedure suppresses normal resolution events.
            let mut control = g.clone();
            let e = spell(&mut control, &named("Counterspell", "counterspell"), B, vec![O(x)]);
            control.push_to_stack(e);
            ironsmith::game_loop::run_priority_loop_with(&mut control, &mut TriggerQueue::new(), &mut dm)
                .unwrap()
                .expect_complete();
            assert!(control.stack.is_empty());
            assert_eq!(hand(&control, A), 1);
            let e = spell(&mut g, d, A, vec![]);
            g.push_to_stack(e);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::run_priority_loop_with(&mut g, &mut q, &mut dm)
                .unwrap()
                .expect_complete();
            assert!(g.stack.is_empty());
            assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
            assert!(from(q, s).entries.is_empty());
            assert!(drain(&mut g, s).entries.is_empty());
            assert_eq!(hand(&g, A), 0);
        }
        27396 => {
            for big in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, A);
                stock(&mut g, 2);
                // Keep the second (target land) mode legal when selecting by ordinal.
                put(&mut g, &named("Forest", "forest"), A);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                let mut q = TriggerQueue::new();
                generate_and_queue_step_triggers(&mut g, &mut q);
                assert_eq!(q.entries[0].source, s);
                dm.mode = Some(2);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                assert_eq!(g.stack[0].chosen_modes, Some(vec![2]));
                if big {
                    unit(&mut g, A, 3, 1);
                }
                pop(&mut g, &mut dm);
                assert_eq!(hand(&g, A), usize::from(big));
            }
        }
        27398..=27401 => {
            let mut g = table(false);
            put(&mut g, d, A);
            let x = if c.id == 27398 {
                put(&mut g, &named("Hero of Bladehold", "hero-of-bladehold"), A)
            } else {
                unit(&mut g, A, 2, 2)
            };
            let y = unit(&mut g, A, 2, 2);
            if c.id == 27400 {
                let w = put(&mut g, &named("Jace Beleren", "jace-beleren"), B);
                g.remove_summoning_sickness(x);
                let (ok, q) = declare(&mut g, &[(x, AttackTarget::Planeswalker(w))]);
                assert!(ok);
                run_queue(&mut g, q, 1, None);
                assert_eq!(stats(&g, x), (2, 2));
            } else if c.id == 27398 {
                let q = attack(&mut g, &[(x, B)]);
                run_queue(&mut g, q, 3, None);
                assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 3);
                counters(&g, 2);
                assert_eq!(g.current_power(x), Some(4));
                assert!(pending(&mut g).entries.is_empty());
            } else {
                let q = from(
                    attack(&mut g, &[(x, B), (y, if c.id == 27401 { C } else { B })]),
                    x,
                );
                stack(&mut g, q, 1, None);
                if c.id == 27401 {
                    gone(&mut g, y);
                    assert!(g.leave_game(C).unwrap());
                }
                pop(&mut g, &mut dm);
                assert_eq!(stats(&g, x), if c.id == 27401 { (4, 4) } else { (3, 3) });
            }
        }
        27421 => {
            let s = put(&mut g, d, A);
            let x = put(&mut g, &plain(), A);
            attach(&mut g, s, x);
            stock(&mut g, 1);
            let top =
                g.create_object_from_definition(&named("Lightning Bolt", "lightning-bolt"), A, LIB);
            refresh(&mut g);
            assert!(g.current_has_static_ability_id(x, K::LookAtTopCardOfLibrary));
            g.effect_store.grant_registry.grant_play_from_to_card(
                top,
                LIB,
                A,
                PlayFromConstraints::default(),
                GrantSource::Effect {
                    source_id: s,
                    expires_end_of_turn: 2,
                },
            );
            fund(&mut g, "r");
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==top))
                .unwrap();
            let mut window = Window(false);
            action(&mut g, A, a, &mut window).unwrap();
            assert!(window.0 && g.static_library_top_visible_during_announcements(A));
        }
        27436 => {
            let s = put(&mut g, d, A);
            let x = unit(&mut g, B, 1, 4);
            for p in [A, B] {
                g.create_object_from_definition(&plain(), p, LIB);
            }
            let q = from(step(&mut g, false), s);
            run_queue(&mut g, q, 1, None);
            assert_eq!(g.counter_count(x, P) + g.counter_count(s, P), 2);
            assert_eq!(hand(&g, A) + hand(&g, B), 1);
            assert_eq!(hand(&g, A), usize::from(g.counter_count(x, P) == 2));
            counters(&g, 0);
        }
        27446 => {
            for n in [0, 1, 3] {
                let mut g = game();
                for _ in 0..n {
                    unit(&mut g, B, 1, 2);
                }
                unit(&mut g, A, 1, 2);
                fund(&mut g, "4brg");
                dm.num = Some(2);
                dm.limit = Some(2);
                let x = play(&mut g, d, &mut dm);
                let k = g.object(x).unwrap().stable_id;
                assert_eq!(g.stack.len(), 2);
                pop(&mut g, &mut dm);
                pop(&mut g, &mut dm);
                let s = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.counter_count(s, P), 2 * (1 + n.min(2)));
            }
        }
        27469..=27473 => {
            let x = unit(&mut g, A, 3, 5);
            let k = g.object(x).unwrap().stable_id;
            let y = typed(&mut g, B, Subtype::Wall);
            let q = attack(&mut g, &[(x, B)]);
            assert!(q.entries.is_empty());
            block(&mut g, x, y);
            if c.id == 27469 {
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                g.combat = None;
                fund(&mut g, "u");
                let id = g.create_object_from_definition(d, A, H);
                assert!(castable(&g, id));
                assert!(g.creature_was_blocked_by_this_turn(x, y));
                // The compiled target declaration binds the Wall first.
                let e = spell(&mut g, d, A, vec![O(y), O(x)]);
                resolve(&mut g, e);
                assert_eq!(g.counter_count(x, CounterType::Glyph), 3);
            } else if c.id <= 27471 {
                let p = if c.id == 27471 { A } else { B };
                cast(&mut g, d, p, 0, vec![O(y)]);
                let q = damage_step(&mut g, blocked(x, y));
                assert_eq!(g.damage_on(y), 3);
                run_queue(&mut g, q, 1, None);
                assert_eq!(life(&g, p), 23);
            } else {
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                g.combat = None;
                let src = if c.id == 27472 { B } else { A };
                let e = spell(&mut g, d, src, vec![O(y)]);
                g.push_to_stack(e);
                pop(&mut g, &mut dm);
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_ne!(z, x);
                assert!(g.battlefield.contains(&z));
                assert_eq!(g.current_controller(z), Some(A));
            }
        }
        27502 => {
            let s = put(&mut g, d, A);
            stock(&mut g, 3);
            attack(&mut g, &[(s, B)]);
            assert!(g.is_tapped(s));
            act(&mut g, A, vec![Effect::draw(2)]);
            refresh(&mut g);
            assert!(g.current_has_static_ability_id(s, K::Vigilance) && g.is_tapped(s));
            assert_eq!(stats(&g, s), (4, 6));
        }
        27538 => {
            let mut g = table(false);
            let s = unit(&mut g, A, 1, 2);
            let x = g.create_object_from_definition(d, A, H);
            hit(&mut g, s, B, 1);
            hit(&mut g, s, C, 2);
            fund(&mut g, "3r");
            assert!(castable(&g, x));
            assert!(g.leave_game(C).unwrap());
            assert!(!castable(&g, x));
            fund(&mut g, "1");
            assert!(castable(&g, x));
        }
        27542 => {
            let s = put(&mut g, d, A);
            g.remove_summoning_sickness(s);
            dm.mode = Some(2);
            activate(&mut g, s, &mut dm);
            assert_eq!(g.stack[0].chosen_modes, Some(vec![2]));
            dm.mode = None;
            dm.to = Some(T(B));
            fund(&mut g, "rr");
            for _ in 0..2 {
                play(&mut g, &named("Lightning Bolt", "lightning-bolt"), &mut dm);
                pop(&mut g, &mut dm);
            }
            pop(&mut g, &mut dm);
            assert_eq!(life(&g, A), 22);
        }
        27554 => {
            let s = put(&mut g, d, A);
            act(
                &mut g,
                A,
                vec![Effect::create_token_copy(ChooseSpec::SpecificObject(s))],
            );
            let x = token(&g);
            let q = pending(&mut g);
            assert_eq!(q.entries.len(), 1);
            assert_eq!(q.entries[0].source, x);
            run_queue(&mut g, q, 1, None);
            let y = token(&g);
            assert_ne!(x, y);
            assert!(g.current_has_subtype(y, Subtype::Shrine));
            assert_eq!(stats(&g, y), (1, 1));
        }
        27565 | 27732 => {
            let s = put(&mut g, d, A);
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            if c.id == 27732 {
                let q = from(step(&mut g, false), s);
                run_queue(&mut g, q, 1, None);
                assert_eq!(g.current_controller(token(&g)), Some(B));
                g.turn.turn_number += 2;
            }
            let x = typed(
                &mut g,
                B,
                if c.id == 27565 {
                    Subtype::Goblin
                } else {
                    Subtype::Elf
                },
            );
            let y = typed(&mut g, B, Subtype::Goblin);
            g.remove_summoning_sickness(x);
            g.remove_summoning_sickness(y);
            g.tap(y);
            if c.id == 27732 {
                let t = token(&g);
                g.tap(t);
            }
            assert!(!declare(&mut g.clone(), &[]).0);
            assert!(declare(&mut g.clone(), &[(x, AttackTarget::Player(A))]).0);
            if c.id == 27732 {
                put(&mut g, &named("Ghostly Prison", "ghostly-prison"), A);
                assert!(declare(&mut g, &[]).0);
            }
        }
        27567 => {
            let s = put(&mut g, d, A);
            fund(&mut g, "rr");
            for _ in 0..2 {
                activate(&mut g, s, &mut dm);
            }
            assert_eq!(g.stack.len(), 2);
            for _ in 0..2 {
                pop(&mut g, &mut dm);
                assert!(g.current_has_static_ability_id(s, K::Flying));
            }
            ironsmith::turn::execute_cleanup_step(&mut g);
            assert!(!g.current_has_static_ability_id(s, K::Flying));
        }
        27582 => {
            for sacrifice in [false, true] {
                let mut g = game();
                let x = unit(&mut g, A, 1, 3);
                if sacrifice {
                    act(
                        &mut g,
                        A,
                        vec![Effect::sacrifice(ObjectFilter::creature(), 1)],
                    );
                } else {
                    g.move_object_by_effect(x, GY).unwrap();
                }
                let s = enter(&mut g, d);
                assert_eq!(g.current_power(s), Some(if sacrifice { 3 } else { 1 }));
                assert_eq!(g.current_has_static_ability_id(s, K::Menace), sacrifice);
            }
        }
        27585 => {
            for win in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, A);
                g.force_next_coin_flip(if win { Heads } else { Tails });
                let q = from(step(&mut g, true), s);
                run_queue(&mut g, q, 1, None);
                assert_eq!(g.turn_store.turn_history.completed_coin_flip_count(A), 1);
                assert_eq!(g.counter_count(s, CounterType::Fuse), u32::from(win));
                assert!(g.battlefield.contains(&s));
            }
        }
        27587 => {
            let x = unit(&mut g, A, 2, 3);
            let h = g.create_object_from_definition(d, A, Zone::Stack);
            let mut paid = ironsmith::OptionalCostsPaid::from_costs(&d.optional_costs);
            paid.pay_times(0, 1);
            g.object_mut(h).unwrap().optional_costs_paid = paid.clone();
            let mut e = StackEntry::new(h, A);
            e.optional_costs_paid = paid;
            resolve(&mut g, e);
            let s = g.battlefield[1];
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 1, None);
            let y = unit(&mut g, A, 2, 3);
            assert_eq!(g.current_power(s), Some(2));
            assert_eq!(g.current_power(x), Some(3));
            assert_eq!(g.current_power(y), Some(2));
            for z in [x, s, y] {
                assert_eq!(g.current_has_static_ability_id(z, K::Haste), z != y);
            }
        }
        27604 => {
            for n in 0..=3 {
                let mut g = game();
                let s = put(&mut g, d, A);
                let land = put(&mut g, &named("Forest", "forest"), A);
                g.remove_summoning_sickness(s);
                let i=g.current_abilities(s).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(t) if t.is_runtime_mana_ability(&g,s,A))).unwrap();
                ironsmith::special_actions::perform_activate_mana_ability(
                    &mut g,
                    A,
                    s,
                    i,
                    &mut Mana(n),
                )
                .unwrap();
                assert!(!g.battlefield.contains(&land));
                let m = &g.player(A).unwrap().mana_pool;
                assert_eq!((m.red, m.green), (n, 3 - n));
            }
        }
        27619 | 27620 => {
            let s = put(&mut g, d, A);
            fund(&mut g, "4");
            dm.to = Some(T(B));
            activate(&mut g, s, &mut dm);
            if c.id == 27619 {
                activate(&mut g, s, &mut dm);
                g.force_next_coin_flip(Tails);
                pop(&mut g, &mut dm);
                assert_eq!(g.current_controller(s), Some(B));
                gone(&mut g, s);
            } else {
                change(&mut g, s, Modification::ChangeController(B));
            }
            g.force_next_coin_flip(Tails);
            pop(&mut g, &mut dm);
            let n = if c.id == 27619 { 2 } else { 1 };
            assert_eq!(life(&g, B), 20 - n);
            assert_eq!(
                g.turn_store.turn_history.completed_coin_flip_count(A) as i32,
                n
            );
            if c.id == 27620 {
                assert_eq!(g.current_controller(s), Some(B));
            }
        }
        27624 | 27625 => {
            let s = put(&mut g, d, A);
            let x = unit(&mut g, A, 2, 4);
            let y = unit(&mut g, B, 3, 5);
            let z = unit(&mut g, B, 4, 4);
            let original = if c.id == 27624 {
                vec![O(x)]
            } else {
                vec![O(x), O(x), O(y)]
            };
            let which = if c.id == 27624 {
                named("Electrolyze", "electrolyze")
            } else {
                named("Seeds of Strength", "seeds-of-strength")
            };
            let e = spell(&mut g, &which, B, original.clone());
            let id = e.object_id;
            g.push_to_stack(e);
            dm.to = Some(O(id));
            activate(&mut g, s, &mut dm);
            let new = if c.id == 27624 {
                vec![O(y)]
            } else {
                vec![O(y), O(z), O(x)]
            };
            let mut redirect = Aim(new.clone());
            resolve_stack_entry_with(&mut g, &mut redirect)
                .unwrap()
                .expect_complete();
            assert_eq!(g.stack[0].targets.len(), original.len());
            assert_eq!(g.stack[0].targets, new);
        }
        27631 => {
            for gone_first in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, A);
                let x = put(&mut g, &named("Ice-Fang Coatl", "ice-fang-coatl"), B);
                g.push_to_stack(StackEntry::ability(
                    s,
                    A,
                    vec![Effect::deal_damage(2, ChooseSpec::SpecificObject(x))],
                ));
                if gone_first {
                    gone(&mut g, s);
                }
                pop(&mut g, &mut dm);
                assert_eq!(g.damage_on(x), if gone_first { 2 } else { 0 });
            }
        }
        27633 => {
            for start in [-9, 11] {
                let mut g = game();
                put(&mut g, &named("Platinum Angel", "platinum-angel"), A);
                g.player_mut(A).unwrap().life = start;
                let e = spell(&mut g, d, A, vec![]);
                g.push_to_stack(e);
                dm.num = Some(1);
                pop(&mut g, &mut dm);
                assert_eq!(life(&g, A), if start < 0 { -10 } else { 5 });
                assert_eq!(life(&g, B), 9);
            }
        }
        27635 => {
            for n in [0, 2] {
                let mut g = game();
                for _ in 0..n {
                    g.create_object_from_definition(d, A, GY);
                }
                cast(&mut g, d, A, 0, vec![]);
                counters(&g, n + 2);
                assert_eq!(g.player(A).unwrap().graveyard.len(), n + 1);
            }
        }
        27659 | 27660 | 27751 => {
            let s = put(&mut g, d, A);
            let mut expected = vec![];
            if c.id == 27659 {
                let x = unit(&mut g, B, 2, 3);
                change(&mut g, x, Modification::AddCardTypes(vec![Land]));
                expected = vec![O(x), O(x)];
            }
            attack(&mut g, &[(s, B)]);
            let (ok, mut q) = blocks(&mut g, s, &[]);
            assert!(ok);
            if c.id == 27751 {
                fund(&mut g, "r");
            }
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim(expected.clone())).unwrap();
            if c.id == 27659 {
                assert_eq!(g.stack[0].targets, expected);
                pop(&mut g, &mut dm);
                assert!(g.battlefield.is_empty());
            } else {
                assert!(g.stack.is_empty());
                assert!(g.battlefield.contains(&s));
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if c.id == 27751 { 1 } else { 0 }
                );
            }
        }
        27668 => {
            let s = put(&mut g, d, A);
            g.force_next_coin_flip(Tails);
            let q = from(step(&mut g, true), s);
            run_queue(&mut g, q, 1, None);
            let mine = token(&g);
            sba(&mut g);
            assert!(!g.battlefield.contains(&s));
            let x = unit(&mut g, B, 2, 3);
            g.turn.active_player = B;
            g.remove_summoning_sickness(x);
            assert!(declare(&mut g, &[(x, AttackTarget::Player(A))]).0);
            g.turn.priority_player = Some(A);
            fund(&mut g, "r");
            dm.to = Some(O(x));
            activate(&mut g, mine, &mut dm);
            pop(&mut g, &mut dm);
            assert_eq!(g.damage_on(x), 2);
        }
        27673 => {
            for has in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, A);
                let x = typed(&mut g, B, if has { Subtype::Wall } else { Subtype::Elf });
                g.move_object_by_effect(s, GY).unwrap();
                let mut q = pending(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                assert_eq!(g.stack.len(), usize::from(has));
                if has {
                    assert_eq!(g.stack[0].targets, vec![O(x)]);
                    pop(&mut g, &mut dm);
                    assert!(!g.battlefield.contains(&x));
                }
            }
        }
        27676 => {
            let s = put(&mut g, d, A);
            let mut q = attack(&mut g, &[(s, B)]);
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert!(g.is_tapped(s));
            run_queue(&mut g, from(q, s), 1, Some(T(B)));
            assert_eq!(life(&g, B), 19);
        }
        27697 => {
            for remove in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, A);
                g.force_next_coin_flip(Tails);
                let q = from(attack(&mut g, &[(s, B)]), s);
                run_queue(&mut g, q, 1, None);
                assert_eq!(life(&g, A), 20);
                if remove {
                    gone(&mut g, s);
                }
                let t = g.combat.clone().unwrap();
                damage_step(&mut g, t);
                assert_eq!(
                    (life(&g, A), life(&g, B)),
                    if remove { (20, 20) } else { (15, 20) }
                );
            }
        }
        27698 => {
            for remove in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, A);
                let x = typed(&mut g, B, Subtype::Goblin);
                if remove {
                    gone(&mut g, s);
                }
                let q = from(step(&mut g, false), s);
                run_queue(&mut g, q, usize::from(!remove), None);
                assert_eq!(g.battlefield.contains(&x), remove);
            }
        }
        27708 => {
            let s = put(&mut g, d, A);
            g.add_counters(s, P, 1).unwrap();
            let q = from(step(&mut g, false), s);
            stack(&mut g, q, 1, Some(T(B)));
            g.add_counters(s, P, 2).unwrap();
            pop(&mut g, &mut dm);
            assert_eq!(life(&g, B), 17);
        }
        27725 => {
            cast(&mut g, d, A, 0, vec![]);
            counters(&g, 3);
            put(&mut g, &named("Mountain", "mountain"), B);
            let b = unit(&mut g, B, 1, 4);
            let x = g.battlefield[0];
            let y = g.battlefield[1];
            change(
                &mut g,
                x,
                Modification::RewriteText(
                    ironsmith_core::TextChange::basic_land_type(Subtype::Mountain, Subtype::Island)
                        .unwrap(),
                ),
            );
            for a in [x, y] {
                assert_eq!(
                    ironsmith::can_block(g.object(a).unwrap(), g.object(b).unwrap(), &g),
                    a == x
                );
            }
        }
        27739..=27741 => {
            let s = put(&mut g, d, A);
            let x = unit(&mut g, B, 1, 5);
            let protected = unit(&mut g, B, 1, 5);
            grant(&mut g, protected, StaticAbility::shroud());
            g.remove_summoning_sickness(s);
            let mut seen = vec![];
            // Exactly four legal targets. Exercise each random index once rather than relying on a frequency threshold.
            for seed in 1..=4 {
                let mut h = g.clone();
                h.queue_transcript_random_seeds([seed]);
                activate(&mut h, s, &mut dm);
                assert_eq!(h.stack[0].targets.len(), 1);
                let t = h.stack[0].targets[0];
                seen.push(t);
                assert_eq!(life(&h, B), 20);
                assert_eq!(h.damage_on(s), 0);
                if c.id == 27740 && t == O(x) {
                    gone(&mut h, x);
                }
                pop(&mut h, &mut dm);
                if t == O(s) {
                    assert_eq!(h.damage_on(s), 2);
                }
                if t == T(B) {
                    assert_eq!(life(&h, B), 18);
                }
                if t == O(x) && c.id == 27740 {
                    assert_eq!(life(&h, A) + life(&h, B), 40);
                    assert_eq!(h.damage_on(s), 0);
                }
            }
            for t in [O(s), O(x), T(A), T(B)] {
                assert_eq!(seen.iter().filter(|&&v| v == t).count(), 1);
            }
        }
        27753 => {
            for n in [1, 2] {
                let mut g = game();
                for _ in 0..n {
                    put(&mut g, d, A);
                }
                let s = unit(&mut g, A, 3, 4);
                let x = unit(&mut g, B, 2, 3);
                let y = unit(&mut g, B, 2, 3);
                attack(&mut g, &[(s, B)]);
                assert!(!blocks(&mut g.clone(), s, &[x]).0);
                assert!(blocks(&mut g, s, &[x, y]).0);
            }
        }
        27768 => {
            for pay in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, A);
                fund(&mut g, "r");
                dm.to = Some(T(B));
                play(&mut g, &named("Lightning Bolt", "lightning-bolt"), &mut dm);
                assert_eq!(g.stack.last().unwrap().object_id, s);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                fund(&mut g, "1");
                dm.decline = !pay;
                pop(&mut g, &mut dm);
                counters(&g, usize::from(pay));
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if pay { 0 } else { 1 }
                );
            }
        }
        27769 | 27771 => {
            stock(&mut g, 4);
            let x = put(&mut g, &named("Doomed Traveler", "doomed-traveler"), A);
            let s = enter(&mut g, d);
            let q = drain(&mut g, s);
            stack(&mut g, q, 1, None);
            dm.limit = Some(usize::from(c.id == 27771));
            dm.decline = c.id == 27769;
            pop(&mut g, &mut dm);
            assert!(g.stack.is_empty());
            assert_eq!(g.battlefield.contains(&x), c.id == 27769);
            assert_eq!(hand(&g, A), usize::from(c.id == 27771));
            if c.id == 27771 {
                counters(&g, 0);
                let q = pending(&mut g);
                run_queue(&mut g, q, 1, None);
                counters(&g, 1);
            }
        }
        _ => unreachable!(),
    }
}
struct Aim(Vec<Target>);
impl DecisionMaker for Aim {
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        self.0.clone()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
}
struct Mana(u64);
impl DecisionMaker for Mana {
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        (0..c.count)
            .map(|_| {
                if self.0 > 0 {
                    self.0 -= 1;
                    Color::Red
                } else {
                    Color::Green
                }
            })
            .collect()
    }
}
