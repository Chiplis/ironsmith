//! Individual control and timing scenarios from Sky Swallower through Song of Blood.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
fn named(name: &str) -> CardDefinition {
    let route = name
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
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
fn grant(g: &mut GameState, x: ObjectId, s: S) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(x),
            Modification::AddAbility(s),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
struct Choose(bool, Option<ObjectId>);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.1 {
            assert!(c.requirements[0].legal_targets.contains(&Target::Object(t)));
            vec![Target::Object(t)]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choose(yes, None))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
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
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) {
    let s = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, p).with_targets(ts));
    resolve(g, true)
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
    apply_attacker_declarations_with_dm(g, &mut co, &mut q, &ds, &mut Choose(true, None))
        .map_err(|e| format!("{e:?}"))?;
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    Ok(q)
}
fn start(g: &mut GameState, xs: &[ObjectId]) -> TriggerQueue {
    attack(
        g,
        &xs.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    )
    .unwrap()
}
fn trig(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, t: Option<ObjectId>, n: usize) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Choose(true, t)).unwrap();
    assert_eq!(g.stack.len(), n);
}
use ironsmith::{
    CardType as T, ChooseSpec, Effect,
    continuous::PtSublayer,
    decisions::context::SelectObjectsContext,
    game_loop::{check_and_apply_sbas, try_drain_pending_trigger_events},
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, x: ObjectId, p: i32, t: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: p.into(),
            toughness: t.into(),
            sublayer: PtSublayer::Setting,
        },
    )
}
fn power(g: &GameState, x: ObjectId) -> i32 {
    g.current_power(x).unwrap()
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut co = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|&(blocker, blocking)| BlockerDeclaration { blocker, blocking })
        .collect::<Vec<_>>();
    apply_multiplayer_blocker_declarations(g, &mut co, &mut q, &ds).unwrap();
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    q
}
fn damage_step(g: &mut GameState, first: bool) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let es = ironsmith::execute_combat_damage_step(g, &co, first);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &es, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn leave(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn sba(g: &mut GameState) {
    check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
}
fn resolve_all(g: &mut GameState) {
    while !g.stack.is_empty() {
        resolve(g, true)
    }
}
fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn deal(g: &mut GameState, x: ObjectId, t: ChooseSpec, n: i32) -> TriggerQueue {
    let p = g.current_controller(x).unwrap();
    g.push_to_stack(StackEntry::ability(x, p, vec![Effect::deal_damage(n, t)]));
    resolve(g, true);
    pending(g)
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&unit(), p, z);
    }
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn count(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
use super::myriad::{act, fund};
use ironsmith::{LegalAction, decisions::context::SelectOptionsContext};
#[derive(Default)]
struct Picks {
    public_view: bool,
    choose_none: bool,
    ts: Vec<Target>,
    ids: Vec<ObjectId>,
    modes: Vec<usize>,
    views: Vec<(PlayerId, ObjectId)>,
    looks: Vec<(PlayerId, usize, Vec<ObjectId>)>,
    num: Option<u32>,
    revealed: Vec<String>,
}
impl DecisionMaker for Picks {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.choose_none {
            assert!(c.requirements.iter().all(|r| r.min_targets == 0));
            return vec![];
        }
        if !self.ts.is_empty() {
            for t in &self.ts {
                assert!(
                    c.requirements.iter().any(|r| r.legal_targets.contains(t)),
                    "illegal target {t:?}"
                );
            }
        }
        if self.ts.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.ts.clone()
        }
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v = c
            .candidates
            .iter()
            .filter(|v| v.legal && (self.ids.is_empty() || self.ids.contains(&v.id)))
            .map(|v| v.id)
            .collect::<Vec<_>>();
        v.truncate(c.max.unwrap_or(v.len()));
        v
    }
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        self.num.unwrap_or(c.max).clamp(c.min, c.max)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_text(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::TextInputContext,
    ) -> String {
        "Grizzly Bears".into()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(choice) = c
            .options
            .iter()
            .find(|v| v.legal && v.object_id.is_some_and(|id| self.ids.contains(&id)))
        {
            return vec![choice.index];
        }
        if !self.modes.is_empty() {
            return self.modes.clone();
        }
        First.decide_options(g, c)
    }
    fn view_cards(
        &mut self,
        g: &GameState,
        p: PlayerId,
        ids: &[ObjectId],
        c: &ironsmith::decisions::context::ViewCardsContext,
    ) {
        self.public_view |= c.public;
        self.looks.push((p, g.battlefield.len(), ids.to_vec()));
        {
            for &id in ids {
                self.views.push((p, id));
                self.revealed.push(g.object(id).unwrap().name.to_string());
            }
        }
    }
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        c.targets
            .iter()
            .map(|v| (v.target.clone(), c.total / c.targets.len() as u32))
            .collect()
    }
}
fn execute(g: &mut GameState, dm: &mut Picks) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn cast(g: &mut GameState, d: &CardDefinition) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A));
}
fn action(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| match a {
            LegalAction::ActivateAbility { source, .. }
            | LegalAction::ActivateManaAbility { source, .. } => *source == x,
            LegalAction::CastSpell { spell_id, .. } => *spell_id == x,
            LegalAction::PlayLand { land_id } => *land_id == x,
            _ => false,
        })
}
fn step(g: &mut GameState, up: bool) -> TriggerQueue {
    g.turn.phase = if up { Phase::Beginning } else { Phase::Ending };
    g.turn.step = Some(if up { Step::Upkeep } else { Step::End });
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn do_action(g: &mut GameState, x: ObjectId, dm: &mut Picks) {
    let a = action(g, x).unwrap();
    act(g, A, a, dm).unwrap()
}
fn push(g: &mut GameState, mut q: TriggerQueue, dm: &mut Picks) {
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn at_combat(g: &mut GameState) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
use ironsmith::{ColorSet, EffectContext, ManaSymbol};
fn hit(g: &mut GameState, x: ObjectId) -> TriggerQueue {
    start(g, &[x]);
    block(g, &[]);
    damage_step(g, false)
}
fn pend(g: &mut GameState, dm: &mut Picks) {
    let q = pending(g);
    push(g, q, dm);
}
fn counter(g: &mut GameState, victim: ObjectId) {
    let source = g.new_object_id();
    let mut ctx = EffectContext::new_default(source, B);
    ironsmith::effects::execute_effect(
        g,
        &Effect::counter(ChooseSpec::SpecificObject(victim)),
        &mut ctx,
    )
    .unwrap();
    assert!(!g.stack.iter().any(|e| e.target_id() == victim));
}

use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Graveyard as GY, Hand as H, Library as L, Stack as ST};
fn add(g: &mut GameState, p: PlayerId, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn announce(g: &mut GameState, d: &CardDefinition, cost: &str, dm: &mut Picks) -> ObjectId {
    let x = add(g, A, d, H);
    fund(g, cost);
    do_action(g, x, dm);
    g.stack.last().unwrap().target_id()
}
fn enters(g: &mut GameState, c: &Case) -> ObjectId {
    spell(g, &c.def, A, vec![]);
    *g.battlefield.last().unwrap()
}
fn sky(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        59748 => {
            let x = body(&mut g, B);
            let y = place(&mut g, A, &named("Pacifism"));
            attach(&mut g, y, x);
            let s = enters(&mut g, c);
            dm.ts = vec![P(B)];
            pend(&mut g, &mut dm);
            resolve(&mut g, true);
            assert_eq!(g.current_controller(y), Some(B));
            assert_eq!(g.current_controller(s), Some(A));
            assert_eq!(
                g.object(y).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            )
        }
        59818 => {
            let s = place(&mut g, A, &c.def);
            fill(&mut g, A, L, 4);
            for n in [0, 1, 4] {
                let x = body(&mut g, A);
                if n > 0 {
                    g.add_counters(x, PLUS, n).unwrap();
                }
                g.move_object_by_effect(x, GY).unwrap();
                let q = pending(&mut g);
                trig(&mut g, q, s, None, usize::from(n > 0));
                resolve_all(&mut g)
            }
            assert_eq!(hand(&g, A), 2)
        }
        59822 => {
            let mut seen = [false; 2];
            for seed in 1..36 {
                let mut h = game();
                h.set_random_seed(seed);
                let s = place(&mut h, A, &c.def);
                let p = power(&h, s);
                let q = start(&mut h, &[s]);
                trig(&mut h, q, s, None, 1);
                resolve(&mut h, true);
                let won = h.object_has_ability(s, &S::flying());
                seen[won as usize] = true;
                assert_eq!(power(&h, s), p + won as i32);
                block(&mut h, &[]);
                damage_step(&mut h, false);
                assert_eq!(life(&h, B), 20 - p - won as i32);
                if seen == [true; 2] {
                    break;
                }
            }
            assert_eq!(seen, [true; 2])
        }
        59843 | 59877 | 59878 => {
            let spider = c.id == 59843;
            let x = body(&mut g, A);
            let y = body(&mut g, if spider { B } else { A });
            let s = if spider {
                enters(&mut g, c)
            } else {
                place(&mut g, A, &c.def)
            };
            let q = if spider {
                pending(&mut g)
            } else {
                fund(&mut g, "gugu");
                at_combat(&mut g)
            };
            trig(&mut g, q, s, None, 1);
            assert!(g.stack[0].targets.is_empty());
            dm.ids = vec![x];
            execute(&mut g, &mut dm);
            if spider {
                assert!(!g.battlefield.contains(&x))
            } else {
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 2)
            }
            let q = pending(&mut g);
            trig(&mut g, q, s, Some(y), 1);
            assert_eq!(g.stack[0].targets, vec![O(y)]);
            assert_eq!(power(&g, y), 3);
            resolve(&mut g, true);
            if spider {
                assert!(!g.battlefield.contains(&y))
            } else {
                assert_eq!(g.counter_count(y, PLUS), 1);
                assert!(g.object_has_ability(y, &S::flying()))
            }
        }
        59884 | 59886 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, A);
            g.add_counters(x, PLUS, 2).unwrap();
            if c.id == 59886 {
                place(&mut g, A, &named("Hardened Scales"));
            }
            let q = hit(&mut g, s);
            trig(&mut g, q, s, Some(x), 1);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(x, PLUS), if c.id == 59886 { 4 } else { 3 })
        }
        59887 | 59888 => {
            fill(&mut g, A, L, 2);
            let s = enters(&mut g, c);
            pend(&mut g, &mut dm);
            execute(&mut g, &mut dm);
            assert_eq!(g.exile.len(), 2);
            change(&mut g, s, Modification::ChangeController(B));
            stage(&mut g, s, true, 0, vec![]);
            assert_eq!((hand(&g, A), hand(&g, B)), (1, 0));
            leave(&mut g, s);
            assert_eq!(g.exile.len(), 2);
            assert_eq!(hand(&g, A), 1)
        }
        59895 => {
            let d = named("Command Tower");
            place(&mut g, B, &d);
            place(&mut g, B, &named("Forest"));
            let s = enters(&mut g, c);
            assert_eq!(power(&g, s), 1);
            let x = place(&mut g, B, &d);
            assert_eq!((power(&g, s), g.current_toughness(s)), (2, Some(2)));
            leave(&mut g, x);
            assert_eq!(power(&g, s), 1)
        }
        _ => unreachable!(),
    }
}
fn slash(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        59932 => {
            let x = add(&mut g, A, &c.def, GY);
            add(&mut g, A, &named("Sol Ring"), GY);
            fill(&mut g, A, GY, 4);
            fund(&mut g, "3u");
            do_action(&mut g, x, &mut dm);
            resolve(&mut g, true);
            assert_eq!(g.exile.len(), 5);
            let s = g.battlefield[0];
            g.remove_summoning_sickness(s);
            let mut h = g.clone();
            let q = hit(&mut h, s);
            trig(&mut h, q, s, None, 1);
            execute(&mut h, &mut dm);
            assert_eq!(h.stack.len(), 1);
            assert_eq!(h.exile.len(), 4);
            let z = g.move_object_by_effect(s, Zone::Exile).unwrap();
            let y = g.move_object_by_effect(z, BF).unwrap();
            g.remove_summoning_sickness(y);
            let q = hit(&mut g, y);
            assert_eq!(count(&q, y), 0);
            assert_eq!(g.exile.len(), 5)
        }
        59937 => {
            place(&mut g, A, &c.def);
            announce(&mut g, &named("Sol Ring"), "3uu", &mut dm);
            pend(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 2);
            execute(&mut g, &mut dm);
            assert_eq!(g.battlefield.len(), 2);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2)
        }
        59948 => {
            let y = body(&mut g, B);
            let x = add(&mut g, A, &c.def, ST);
            g.push_to_stack(StackEntry::new(x, A).with_targets(vec![O(y)]));
            body(&mut g, A);
            body(&mut g, A);
            place(&mut g, A, &named("Bonesplitter"));
            resolve(&mut g, true);
            assert_eq!(g.damage_on(y), 3)
        }
        59952 => {
            let d = named("Grizzly Bears");
            let x = add(&mut g, B, &d, H);
            let y = add(&mut g, B, &d, L);
            let z = add(&mut g, B, &d, GY);
            dm.ids = vec![x];
            let s = add(&mut g, A, &c.def, ST);
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![P(B)]));
            execute(&mut g, &mut dm);
            assert_eq!(g.exile.len(), 1);
            assert_eq!(hand(&g, B), 0);
            assert!(
                g.player(B).unwrap().library.contains(&y)
                    && g.player(B).unwrap().graveyard.contains(&z)
            )
        }
        59964 | 59965 => {
            let (p, t) = if c.id == 59964 { (-1, 5) } else { (1, 3) };
            let a = creature(&mut g, "One", p, 3);
            let b = creature(&mut g, "Two", t, 4);
            let x = body(&mut g, A);
            dm.ids = vec![a, b];
            cast(&mut g, &c.def);
            execute(&mut g, &mut dm);
            assert!(g.battlefield.contains(&a) && g.battlefield.contains(&b));
            assert!(!g.battlefield.contains(&x))
        }
        59967 => {
            let s = place(&mut g, A, &c.def);
            let p = power(&g, s);
            let x = body(&mut g, A);
            assert!(action(&g, s).is_none());
            fund(&mut g, "2");
            dm.ids = vec![x];
            do_action(&mut g, s, &mut dm);
            pend(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(power(&g, s), p + 2);
            assert!(!g.object_has_ability(s, &S::first_strike()));
            resolve(&mut g, true);
            assert!(g.object_has_ability(s, &S::first_strike()))
        }
        59970 => {
            fill(&mut g, A, L, 2);
            let x = place(&mut g, B, &named("Grizzly Bears"));
            dm.ts = vec![O(x)];
            let y = announce(&mut g, &c.def, "2b", &mut dm);
            counter(&mut g, y);
            assert_eq!(hand(&g, A), 0);
            spell(&mut g, &c.def, A, vec![O(x)]);
            assert_eq!(hand(&g, A), 1)
        }
        60003 => {
            let s = enters(&mut g, c);
            dm.ts = vec![P(B)];
            pend(&mut g, &mut dm);
            resolve(&mut g, true);
            assert_eq!(g.current_controller(s), Some(B));
            assert_eq!(count(&step(&mut g, true), s), 0);
            g.turn.active_player = B;
            let q = step(&mut g, true);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert_eq!((life(&g, A), life(&g, B)), (20, 18))
        }
        60069 => {
            let y = body(&mut g, B);
            dm.modes = vec![1];
            announce(&mut g, &c.def, "1r", &mut dm);
            assert!(g.stack[0].targets.is_empty());
            dm.modes.clear();
            execute(&mut g, &mut dm);
            dm.ts = vec![O(y)];
            pend(&mut g, &mut dm);
            assert_eq!(g.stack[0].targets, vec![O(y)]);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(y), 1)
        }
        60080 => {
            fill(&mut g, A, L, 5);
            for n in ["Forest", "Island"] {
                dm.ids.push(add(&mut g, A, &named(n), L))
            }
            cast(&mut g, &c.def);
            execute(&mut g, &mut dm);
            assert_eq!(g.battlefield.len(), 2);
            // Search exposes the library before the two lands enter. Only
            // the subsequent look measures domain.
            let (p, n, looked) = dm.looks.last().expect("post-search look");
            assert_eq!((*p, *n, looked.len()), (A, 2, 2));
            let library = &g.player(A).unwrap().library;
            assert!(looked.iter().all(|id| library.contains(id)));
        }
        60086 => {
            let x = place(&mut g, A, &named("Vampire Nighthawk"));
            let y = place(&mut g, A, &named("Serra Angel"));
            start(&mut g, &[x, y]);
            g.turn.priority_player = Some(A);
            dm.ts = vec![O(y)];
            announce(&mut g, &c.def, "g", &mut dm);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&y) && g.battlefield.contains(&x))
        }
        60110 => {
            let x = body(&mut g, A);
            change(&mut g, x, Modification::ChangeController(B));
            dm.ts = vec![O(x)];
            announce(&mut g, &c.def, "1w", &mut dm);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.current_controller(g.battlefield[0]), Some(A))
        }
        60140 => {
            place(&mut g, A, &c.def);
            place(&mut g, A, &named("Vedalken Orrery"));
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            announce(&mut g, &named("Grizzly Bears"), "1g", &mut dm);
            pend(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 1);
            announce(&mut g, &named("Pestermite"), "2u", &mut dm);
            pend(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 3)
        }
        _ => unreachable!(),
    }
}
fn small(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        60165 => {
            let s = place(&mut g, A, &c.def);
            let y = place(&mut g, A, &named("Ornithopter"));
            let x = place(&mut g, A, &named("Sol Ring"));
            dm.ts = vec![O(y)];
            dm.ids = vec![x];
            do_action(&mut g, s, &mut dm);
            resolve(&mut g, true);
            deal(&mut g, s, ChooseSpec::SpecificObject(y), 3);
            sba(&mut g);
            assert_eq!(g.damage_on(y), 3);
            assert!(g.battlefield.contains(&y));
            ironsmith::turn::execute_cleanup_step(&mut g);
            sba(&mut g);
            assert!(g.battlefield.contains(&y));
            assert_eq!(g.damage_on(y), 0);
            assert!(!g.object_has_ability(y, &S::indestructible()))
        }
        60167 | 60174 | 60321 => {
            let s = place(&mut g, A, &c.def);
            let coach = c.id == 60321;
            add(&mut g, A, &named("Sol Ring"), L);
            add(&mut g, A, &named("Forest"), L);
            if coach {
                change(&mut g, s, Modification::AddCardTypes(vec![T::Creature]));
                set(&mut g, s, 3, 4);
                let q = start(&mut g, &[s]);
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, true);
                g.combat = None;
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
            } else {
                let x = body(&mut g, A);
                dm.ids = vec![x];
                fund(&mut g, "2");
                do_action(&mut g, s, &mut dm);
                resolve(&mut g, true);
                dm.ids.clear()
            }
            assert_eq!(g.player(A).unwrap().library.len(), 2);
            let (name, cost) = if coach {
                ("Divination", "2u")
            } else {
                ("Grizzly Bears", "1g")
            };
            announce(&mut g, &named(name), cost, &mut dm);
            let id = g.stack[0].object_id;
            assert_eq!(g.current_name(id).as_deref(), Some(name));
            pend(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 2);
            execute(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[0].target_id(), id);
            assert_eq!(g.object(g.stack[1].target_id()).unwrap().name, "Sol Ring");
            assert_eq!(g.player(A).unwrap().library.len(), 1);
            assert!(g.exile.is_empty())
        }
        60189 => {
            let s = place(&mut g, A, &c.def);
            spell(&mut g, &named("Memnite"), A, vec![]);
            let x = g.battlefield[1];
            set(&mut g, x, 1, 0);
            let mut q = pending(&mut g);
            check_and_apply_sbas(&mut g, &mut q).unwrap();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(count(&q, s), 2);
            assert!(!g.battlefield.contains(&x));
            dm.ts = vec![P(B)];
            fund(&mut g, "2");
            push(&mut g, q, &mut dm);
            resolve_all(&mut g);
            assert_eq!(life(&g, B), 18)
        }
        60192 | 60193 => {
            let mut g = table();
            body(&mut g, B);
            let s = enters(&mut g, c);
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            execute(&mut g, &mut dm);
            assert!(g.battlefield.is_empty());
            for p in [A, B] {
                assert_eq!(g.player(p).unwrap().graveyard.len(), 1)
            }
            assert!(g.player(C).unwrap().graveyard.is_empty())
        }
        60199 => {
            for n in 0..=4 {
                let x = add(&mut g, A, &c.def, ST);
                g.object_mut(x).unwrap().x_value = Some(n);
                g.push_to_stack(StackEntry::new(x, A).with_x(n));
                resolve(&mut g, true);
                let y = *g.battlefield.last().unwrap();
                assert_eq!(g.is_tapped(y), n < 3);
                assert_eq!(
                    g.counter_count(y, CounterType::Stun),
                    3u32.saturating_sub(n as u32)
                )
            }
        }
        60224..=60226 => {
            let d = named("Mayhem Devil");
            let a = place(&mut g, A, &d);
            let mut land = d.clone();
            land.card.card_types = vec![T::Land];
            let l = place(&mut g, A, &land);
            body(&mut g, B);
            place(&mut g, B, &named("Forest"));
            for p in [A, B] {
                fill(&mut g, p, H, 1)
            }
            spell(&mut g, &c.def, A, vec![]);
            assert!(g.battlefield.is_empty() && g.stack.is_empty());
            for p in [A, B] {
                assert_eq!((life(&g, p), hand(&g, p)), (19, 0));
                assert_eq!(
                    g.player(p).unwrap().graveyard.len(),
                    3 + usize::from(p == A)
                )
            }
            let q = pending(&mut g);
            assert_eq!(count(&q, a), 2, "both simultaneous creature sacrifices");
            assert_eq!(count(&q, l), 4, "land sees both batches");
            assert_eq!(q.entries.len(), 6)
        }
        60262 => {
            let y = add(&mut g, B, &named("Sol Ring"), ST);
            g.push_to_stack(StackEntry::new(y, B));
            let s = enters(&mut g, c);
            dm.ts = vec![O(y)];
            pend(&mut g, &mut dm);
            resolve(&mut g, true);
            assert_eq!(g.exile.len(), 1);
            dm.ts.clear();
            g.remove_summoning_sickness(s);
            let q = start(&mut g, &[s]);
            trig(&mut g, q, s, None, 1);
            execute(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            let x = g.battlefield[1];
            assert_eq!(g.current_controller(x), Some(A));
            leave(&mut g, x);
            g.combat = None;
            g.untap(s);
            let q = start(&mut g, &[s]);
            push(&mut g, q, &mut dm);
            resolve_all(&mut g);
            assert_eq!(g.exile.len(), 1);
            assert_eq!(g.battlefield.len(), 1)
        }
        60271 => {
            let x = add(&mut g, A, &c.def, GY);
            fund(&mut g, "rw");
            dm.ts = vec![P(B)];
            do_action(&mut g, x, &mut dm);
            assert_eq!(
                g.current_colors(g.stack[0].target_id()),
                Some(ColorSet::BLACK)
            );
            resolve(&mut g, true);
            assert_eq!(life(&g, B), 17);
            assert_eq!(g.exile.len(), 1)
        }
        _ => unreachable!(),
    }
}
fn smoke(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        60289 => {
            for pair in [false, true] {
                let mut h = game();
                let a = place(&mut h, A, &c.def);
                let b = if pair {
                    place(&mut h, A, &c.def)
                } else {
                    body(&mut h, A)
                };
                let q = start(&mut h, &[a, b]);
                push(&mut h, q, &mut dm);
                resolve_all(&mut h);
                assert_eq!(h.object_has_ability(a, &S::fear()), pair);
                assert!(h.object_has_ability(b, &S::fear()))
            }
        }
        60291 => {
            place(&mut g, B, &c.def);
            let x = place(&mut g, A, &named("Forest"));
            change(&mut g, x, Modification::AddCardTypes(vec![T::Creature]));
            set(&mut g, x, 2, 2);
            let y = body(&mut g, A);
            let z = place(&mut g, A, &named("Island"));
            for a in [x, y, z] {
                g.tap(a)
            }
            dm.ids = vec![x];
            ironsmith::turn::execute_untap_step_with(&mut g, &mut dm).unwrap();
            assert!(!g.is_tapped(x) && g.is_tapped(y) && !g.is_tapped(z))
        }
        60293 => {
            let x = body(&mut g, A);
            let y = body(&mut g, B);
            grant(
                &mut g,
                x,
                S::protection(ironsmith::ability::ProtectionFrom::CardType(T::Enchantment)),
            );
            let z = add(&mut g, A, &c.def, ST);
            g.push_to_stack(
                StackEntry::new(z, A)
                    .with_targets(vec![O(x), O(y)])
                    .with_x(2),
            );
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 3);
            assert_eq!(
                g.object(g.battlefield[2]).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            )
        }
        60294 | 60295 => {
            let mut g = table();
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, if c.id == 60294 { B } else { A });
            assert!(g.set_face_down(x));
            dm.ts = vec![O(x)];
            fund(&mut g, "1u");
            do_action(&mut g, s, &mut dm);
            assert!(dm.views.is_empty());
            execute(&mut g, &mut dm);
            assert_eq!(dm.views, vec![(A, x)]);
            assert!(!dm.public_view)
        }
        60296 | 60298 => {
            use ironsmith::{Color, decisions::context::ColorsContext};
            struct Hue(bool, usize);
            impl DecisionMaker for Hue {
                fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
                    (0..c.count)
                        .map(|_| {
                            self.1 += 1;
                            if self.0 && self.1 == 2 {
                                Color::Red
                            } else {
                                Color::Blue
                            }
                        })
                        .collect()
                }
            }
            for mixed in [false, true] {
                let mut h = game();
                let s = place(&mut h, A, &c.def);
                let a = action(&h, s).unwrap();
                act(&mut h, A, a, &mut Hue(mixed, 0)).unwrap();
                let p = &h.player(A).unwrap().mana_pool;
                assert_eq!(p.amount(ManaSymbol::Colorless), 0);
                assert_eq!(p.amount(ManaSymbol::Blue), if mixed { 1 } else { 2 });
                assert_eq!(p.amount(ManaSymbol::Red), if mixed { 1 } else { 0 });
                if c.id == 60298 {
                    let x = add(&mut h, A, &named("Mulldrifter"), H);
                    fund(&mut h, "1");
                    do_action(&mut h, x, &mut dm);
                    assert_eq!(h.player(A).unwrap().mana_pool.total(), 0);
                    assert_eq!(h.stack.len(), 1)
                }
            }
        }
        60300 => {
            let s = place(&mut g, A, &c.def);
            g.add_counters(s, CounterType::Soot, 4).unwrap();
            body(&mut g, B);
            place(&mut g, B, &named("Forest"));
            g.turn.active_player = B;
            let q = step(&mut g, true);
            trig(&mut g, q, s, None, 1);
            execute(&mut g, &mut dm);
            assert_eq!(g.battlefield, vec![s])
        }
        60314 => {
            for d in &c.faces {
                g.register_linked_face_definition(d)
            }
            spell(&mut g, &c.faces[1], A, vec![]);
            let s = g.battlefield[0];
            pend(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            let x = g.battlefield[1];
            assert_eq!(power(&g, x), 1);
            g.mark_room_fully_unlocked(s);
            g.refresh_continuous_state().unwrap();
            assert_eq!(
                ironsmith::special_actions::unlocked_room_doors(&g, s).len(),
                2
            );
            assert_eq!(power(&g, x), 1);
            leave(&mut g, s);
            assert_eq!(g.current_toughness(x), Some(1))
        }
        60333 => {
            let s = place(&mut g, A, &c.faces[1]);
            let x = place(&mut g, B, &named("Grizzly Bears"));
            let q = start(&mut g, &[s]);
            trig(&mut g, q, s, Some(x), 1);
            resolve(&mut g, true);
            assert_eq!(g.damage_on(x), 2);
            sba(&mut g);
            assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
            assert!(!g.battlefield.contains(&x))
        }
        60337 => {
            let y = place(&mut g, B, &named("Grizzly Bears"));
            dm.ids = vec![y];
            cast(&mut g, &named("Clone"));
            execute(&mut g, &mut dm);
            let x = g.battlefield[1];
            assert_eq!(g.current_name(x).as_deref(), Some("Grizzly Bears"));
            dm.ts = vec![O(x)];
            announce(&mut g, &c.def, "1b", &mut dm);
            resolve(&mut g, true);
            assert!(g.battlefield.contains(&y) && !g.battlefield.contains(&x))
        }
        60344 => {
            let s = place(&mut g, A, &c.def);
            fill(&mut g, A, L, 2);
            let q = step(&mut g, true);
            trig(&mut g, q, s, None, 1);
            execute(&mut g, &mut dm);
            assert!(g.battlefield.is_empty());
            pend(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 1)
        }
        _ => unreachable!(),
    }
}
fn song(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        60346 => {
            let s = place(&mut g, A, &c.def);
            fill(&mut g, B, L, 4);
            let t = body(&mut g, B);
            g.push_to_stack(StackEntry::ability(t, B, vec![Effect::draw(3)]));
            resolve(&mut g, true);
            assert_eq!(hand(&g, B), 3);
            assert_eq!(g.battlefield.len(), 2);
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 3);
            for n in 3..=5 {
                resolve(&mut g, false);
                assert_eq!(g.battlefield.len(), n)
            }
        }
        60387 => {
            let s = place(&mut g, A, &c.def);
            fund(&mut g, "3");
            dm.num = Some(3);
            do_action(&mut g, s, &mut dm);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 3);
            for &x in &g.battlefield {
                assert_eq!(g.current_subtypes(x).unwrap(), vec![Subtype::Snake]);
                assert_eq!(power(&g, x), 1)
            }
        }
        60449 => {
            let s = place(&mut g, A, &c.def);
            add(&mut g, A, &unit(), H);
            fund(&mut g, "r");
            do_action(&mut g, s, &mut dm);
            execute(&mut g, &mut dm);
            let y = g.battlefield[1];
            assert!(g.object_has_ability(y, &S::haste()));
            for mode in 0..3 {
                let mut h = g.clone();
                if mode == 1 {
                    change(&mut h, y, Modification::ChangeController(B))
                }
                if mode == 2 {
                    let z = h.move_object_by_effect(y, Zone::Exile).unwrap();
                    h.move_object_by_effect(z, BF).unwrap();
                }
                let q = step(&mut h, false);
                push(&mut h, q, &mut dm);
                resolve_all(&mut h);
                assert_eq!(h.battlefield.len(), 1 + usize::from(mode != 0))
            }
        }
        60503 => {
            let x = place(&mut g, A, &c.def);
            assert!(g.current_subtypes(x).unwrap().is_empty());
            let options = Subtype::all_land_types();
            assert!(options.contains(&Subtype::Forest));
            assert!(!options.iter().any(|s| format!("{s:?}") == "Wastes"))
        }
        60527 => {
            let x = body(&mut g, B);
            fill(&mut g, A, L, 3);
            let s = add(&mut g, A, &c.def, ST);
            let id = g.new_object_id();
            let copy = ironsmith::Object::spell_copy_of(g.object(s).unwrap(), id, A);
            g.add_object(copy);
            g.push_to_stack(StackEntry::new(id, A).with_targets(vec![O(x)]));
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 2);
            pend(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 1);
            execute(&mut g, &mut dm);
            assert!(g.is_tapped(x))
        }
        60534 => {
            let mut g = table();
            for p in [A, B, C] {
                fill(&mut g, p, L, 4)
            }
            let s = place(&mut g, A, &c.def);
            let q = start(&mut g, &[s]);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            for p in [A, B, C] {
                assert_eq!(
                    g.player(p).unwrap().graveyard.len(),
                    if p == A { 0 } else { 2 }
                )
            }
        }
        60541 => {
            let mut g = table();
            let s = place(&mut g, A, &c.def);
            assert_eq!(count(&step(&mut g, true), s), 0);
            fill(&mut g, B, H, 1);
            let q = step(&mut g, true);
            trig(&mut g, q, s, None, 1);
            let mut h = g.clone();
            resolve(&mut h, true);
            assert_eq!(h.current_controller(s), Some(B));
            fill(&mut g, C, H, 1);
            resolve(&mut g, true);
            assert_eq!(g.current_controller(s), Some(A))
        }
        60544 => {
            let x = place(&mut g, A, &named("Forest"));
            g.tap(x);
            let y = add(&mut g, B, &named("Sol Ring"), ST);
            g.push_to_stack(StackEntry::new(y, B));
            fill(&mut g, A, L, 5);
            spell(&mut g, &c.def, A, vec![O(y), O(x)]);
            assert!(!g.is_tapped(x));
            assert_eq!((hand(&g, A), g.player(A).unwrap().library.len()), (1, 1));
            assert!(g.stack.is_empty())
        }
        60548 => {
            let x = add(&mut g, A, &named("Bonesplitter"), H);
            assert!(action(&g, x).is_none());
            place(&mut g, A, &c.def);
            do_action(&mut g, x, &mut dm);
            assert_eq!(g.stack.len(), 1)
        }
        60550 => {
            for no in [false, true] {
                let mut h = game();
                if no {
                    place(&mut h, A, &named("Leyline of Punishment"));
                }
                for p in [A, B] {
                    fill(&mut h, p, L, 4)
                }
                let s = place(&mut h, A, &c.def);
                let y = body(&mut h, A);
                set(&mut h, y, 5, 5);
                let mut choice = Picks::default();
                choice.ts = vec![O(y)];
                do_action(&mut h, s, &mut choice);
                resolve(&mut h, true);
                assert!(h.is_tapped(s));
                assert_eq!(power(&h, y), 5);
                hit(&mut h, y);
                assert_eq!(life(&h, B), if no { 15 } else { 20 });
                assert_eq!(
                    (hand(&h, A), hand(&h, B)),
                    (2, 2),
                    "prevention prohibited={no}"
                );
            }
        }
        60567 => {
            let s = place(&mut g, A, &c.def);
            let q = step(&mut g, false);
            dm.modes = vec![3];
            push(&mut g, q, &mut dm);
            execute(&mut g, &mut dm);
            assert!(!g.battlefield.contains(&s));
            let y = g.battlefield[0];
            assert_eq!(g.current_controller(y), Some(B));
            g.turn.active_player = B;
            fill(&mut g, B, L, 2);
            for mode in 0..2 {
                dm.modes = vec![mode];
                let q = step(&mut g, false);
                push(&mut g, q, &mut dm);
                execute(&mut g, &mut dm)
            }
            assert_eq!((hand(&g, B), life(&g, B), life(&g, A)), (1, 22, 18))
        }
        60568 => {
            announce(&mut g, &c.def, "2ubr", &mut dm);
            pend(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            announce(&mut g, &named("Walking Corpse"), "1b", &mut dm);
            pend(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(life(&g, A), 21)
        }
        60589 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            g.tap(x);
            assert!(!g.is_tapped(s));
            let q = step(&mut g, true);
            trig(&mut g, q, s, Some(x), 1);
            resolve(&mut g, true);
            assert!(!g.is_tapped(x))
        }
        60602 | 60604 => {
            for prevent in [false, true] {
                let mut h = game();
                let x = body(&mut h, A);
                let y = body(&mut h, B);
                if c.id == 60602 {
                    grant(&mut h, x, S::wither());
                    grant(&mut h, x, S::lifelink())
                } else {
                    place(&mut h, A, &named("Soul-Scar Mage"));
                }
                if prevent {
                    place(&mut h, A, &c.def);
                }
                deal(&mut h, x, ChooseSpec::SpecificObject(y), 2);
                assert_eq!(h.damage_on(y), 0);
                assert_eq!(
                    h.counter_count(y, CounterType::MinusOneMinusOne),
                    if prevent { 0 } else { 2 }
                );
                if c.id == 60602 {
                    assert_eq!(life(&h, A), 22)
                }
            }
        }
        60606 => {
            let x = place(&mut g, A, &named("Devoted Druid"));
            g.tap(x);
            assert!(action(&g, x).is_some());
            place(&mut g, A, &c.def);
            assert!(action(&g, x).is_none())
        }
        60633 => {
            let s = place(&mut g, A, &c.def);
            let y = body(&mut g, B);
            let a = body(&mut g, A);
            let t = place(&mut g, A, &named("Tangle Wire"));
            g.add_counters(t, CounterType::Fade, 1).unwrap();
            g.turn.active_player = B;
            let q = step(&mut g, true);
            trig(&mut g, q, t, None, 1);
            execute(&mut g, &mut dm);
            assert!(g.is_tapped(y));
            assert_eq!(count(&pending(&mut g), s), 0);
            g.untap(y);
            stage(&mut g, s, false, 0, vec![O(y)]);
            let q = pending(&mut g);
            trig(&mut g, q, s, Some(a), 1);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(a, PLUS), 1)
        }
        60664 => {
            let mut g = table();
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            let p = power(&g, s);
            stage(&mut g, s, true, 0, vec![O(x)]);
            attack(&mut g, &[(s, At::Player(C))]).unwrap();
            block(&mut g, &[]);
            damage_step(&mut g, false);
            assert_eq!(life(&g, C), 20);
            assert_eq!(g.damage_on(x), p as u32)
        }
        60681 => {
            for has in [false, true] {
                let mut h = game();
                let s = place(&mut h, A, &c.def);
                let own = place(&mut h, A, &named("Glorious Anthem"));
                if has {
                    place(&mut h, B, &named("Glorious Anthem"));
                }
                let q = hit(&mut h, s);
                push(&mut h, q, &mut dm);
                assert_eq!(h.stack.len(), has as usize);
                resolve_all(&mut h);
                assert_eq!(h.battlefield.len(), 2);
                assert!(h.battlefield.contains(&own))
            }
        }
        60697 | 60698 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            let y = body(&mut g, B);
            for t in [x, if c.id == 60697 { y } else { x }] {
                let q = hit(&mut g, s);
                trig(&mut g, q, s, Some(t), 1);
                resolve(&mut g, true);
                assert!(g.is_tapped(t));
                g.combat = None;
                g.untap(s)
            }
            g.tap(y);
            g.turn.active_player = B;
            ironsmith::turn::execute_untap_step(&mut g);
            assert!(g.is_tapped(x));
            assert_eq!(g.is_tapped(y), c.id == 60697);
            leave(&mut g, s);
            ironsmith::turn::execute_untap_step(&mut g);
            assert!(!g.is_tapped(x) && !g.is_tapped(y))
        }
        60700 => {
            let s = body(&mut g, A);
            fill(&mut g, A, L, 3);
            add(&mut g, A, &named("Forest"), L);
            spell(&mut g, &c.def, A, vec![]);
            assert_eq!(power(&g, s), 3);
            for p in [6, 9] {
                let q = start(&mut g, &[s]);
                push(&mut g, q, &mut dm);
                resolve_all(&mut g);
                assert_eq!(power(&g, s), p);
                g.combat = None;
                g.untap(s)
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "sky" => sky(c),
        "slash" => slash(c),
        "small" => small(c),
        "smoke" => smoke(c),
        "song" | "unsupported:poetic-form" => song(c),
        _ => unreachable!(),
    }
}
