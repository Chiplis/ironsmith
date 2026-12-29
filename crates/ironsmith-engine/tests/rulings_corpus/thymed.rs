use super::*;
use ironsmith::{
    AttackTarget as At, AttackerDeclaration, CardType as T, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::BooleanContext,
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
const P: CounterType = CounterType::PlusOnePlusOne;
fn table(n: usize) -> GameState {
    let mut g = GameState::new((0..n).map(|i| format!("Player {i}")).collect(), 40);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn named(name: &str, _role: &str) -> CardDefinition {
    let route = name
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn stack(g: &mut GameState, mut q: TriggerQueue, id: ObjectId) -> usize {
    q.entries.retain(|e| e.source == id);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
}
fn declare(g: &mut GameState, ds: &[(ObjectId, At)]) -> TriggerQueue {
    ready(g);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut combat, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(combat);
    q
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn fighter(g: &mut GameState, p: PlayerId, sub: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Fighter")
        .card_types(vec![T::Creature])
        .subtypes(vec![sub])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    place(g, &d, p)
}
fn named_a(g: &mut GameState, n: &str, r: &str) -> ObjectId {
    place(g, &named(n, r), A)
}
fn vanilla(g: &mut GameState) -> ObjectId {
    fighter(g, A, Subtype::Goblin)
}
fn go(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    declare(
        g,
        &ids.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    )
}
fn count(q: &TriggerQueue, id: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == id).count()
}
fn targets(g: &mut GameState, q: TriggerQueue, id: ObjectId, n: usize) {
    assert_eq!(stack(g, q, id), n);
    assert_eq!(g.stack.len(), n);
}
fn filler(g: &mut GameState, p: PlayerId, t: T, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Filler")
        .card_types(vec![t])
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let ds = ds
        .iter()
        .map(|&(b, x)| BlockerDeclaration {
            blocker: b,
            blocking: x,
        })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    apply_multiplayer_blocker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    assert!(combat.block_declaration_complete);
    g.combat = Some(combat);
    q
}
use ironsmith::{
    AbilityKind, TurnRunner, TurnRunnerState as State, static_abilities::StaticAbilityId as K,
};
struct Decide(bool);
impl DecisionMaker for Decide {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Decide(yes))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn last_ability(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let (i, e) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) => Some((i, a.effects)),
            _ => None,
        })
        .last()
        .unwrap();
    let o = g.object(s).unwrap();
    let e = StackEntry::ability(s, A, e)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(ts);
    g.push_to_stack(e);
    resolve(g, true)
}
fn grant(g: &mut GameState, x: ObjectId, s: S) {
    change(g, x, Modification::AddAbility(s));
}
fn power(g: &GameState, x: ObjectId) -> i32 {
    g.current_power(x).unwrap()
}
fn life(g: &GameState) -> i32 {
    g.player(B).unwrap().life
}
use super::myriad::{act, fund};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L};
use ironsmith::{
    Effect, LegalAction, ManaCost, SelectObjectsContext,
    decisions::context::{SelectOptionsContext, TargetsContext},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
    },
};

fn body(n: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![T::Creature])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(n, n))
        .build()
}
fn execute(g: &mut GameState, p: PlayerId, e: Effect) {
    let x = g.new_object_id();
    g.push_to_stack(StackEntry::ability(x, p, vec![e]));
    resolve(g, true);
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    let k = g.object(id).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(id, A));
    resolve(g, true);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn queue(g: &mut GameState, s: ObjectId, n: usize) {
    let q = drain(g);
    targets(g, q, s, n);
}
fn end(g: &mut GameState) {
    g.combat = None;
    let mut q = TriggerQueue::new();
    TurnRunner::from_state_for_sync(State::EndStep)
        .advance(g, &mut q)
        .unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    while !g.stack.is_empty() {
        resolve(g, true);
    }
}
fn remove(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, X).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn can(g: &GameState, p: PlayerId, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| match a {
            LegalAction::ActivateAbility { source, .. } => *source == x,
            LegalAction::CastSpell { spell_id, .. } => *spell_id == x,
            _ => false,
        })
}
struct Pick(ObjectId);
impl DecisionMaker for Pick {
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        assert_eq!(c.total, 1);
        let t = Target::Object(self.0);
        assert!(c.targets.iter().any(|a| a.target == t));
        vec![(t, 1)]
    }

    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert!(
            c.requirements[0]
                .legal_targets
                .contains(&Target::Object(self.0))
        );
        vec![Target::Object(self.0)]
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.candidates.iter().any(|x| x.legal && x.id == self.0) {
            vec![self.0]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id == Some(self.0))
        {
            vec![o.index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn aimed(g: &mut GameState, s: ObjectId, x: ObjectId) {
    let mut q = drain(g);
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(x)).unwrap();
    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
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
use ironsmith::{ChooseSpec as Ch, ManaSymbol};
fn harm(g: &mut GameState) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let ev = ironsmith::execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &ev, &mut q);
    q
}
fn hand(g: &GameState) -> usize {
    g.player(A).unwrap().hand.len()
}
fn cast(g: &mut GameState, p: PlayerId, d: &CardDefinition) {
    let x = g.create_object_from_definition(d, p, H);
    g.turn.priority_player = Some(p);
    let a = can(g, p, x).unwrap();
    act(g, p, a, &mut First).unwrap();
}
fn token(g: &GameState, t: Subtype) -> ObjectId {
    *g.battlefield
        .iter()
        .find(|&&x| g.current_has_subtype(x, t))
        .unwrap()
}
fn set(g: &mut GameState, x: ObjectId, n: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) {
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(ts));
    resolve(g, true);
}
use ironsmith::{OptionalCostsPaid, continuous::PtSublayer};
fn step(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.phase = Phase::Beginning;
    g.turn.active_player = p;
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn mana(g: &GameState, p: PlayerId, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
}
fn clean(g: &mut GameState) {
    ironsmith::apply_state_based_actions(g).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap()
}
fn upkeep(g: &mut GameState, s: ObjectId) {
    let q = step(g, A, Step::Upkeep);
    targets(g, q, s, 1)
}
fn cleanup(g: &mut GameState) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::Cleanup);
    ironsmith::turn::execute_cleanup_step(g);
    refresh(g)
}
fn value(g: &GameState, x: ObjectId) -> u32 {
    ironsmith::UnifiedObjectSnapshot::from_object(g.object(x).unwrap(), g).mana_value() as u32
}
fn pay(g: &mut GameState, x: ObjectId) {
    let a = can(g, A, x).unwrap();
    act(g, A, a, &mut First).unwrap()
}
struct Many(bool);
impl DecisionMaker for Many {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        2.clamp(c.min, c.max)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|a| a.legal)
            .take(c.max.unwrap_or(usize::MAX))
            .map(|a| a.id)
            .collect()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.0
            && c.max == 1
            && let Some(o) = c.options.iter().rev().find(|o| o.legal)
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
}
fn pop(g: &mut GameState, d: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    refresh(g)
}
fn piles(c: &Case) {
    struct Piles(ObjectId, bool, usize);
    impl DecisionMaker for Piles {
        fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
            if c.player != A {
                return vec![];
            }
            self.2 += 1;
            c.candidates
                .iter()
                .filter(|v| v.legal && (!self.1 || self.2 != 1 || v.id == self.0))
                .map(|v| v.id)
                .collect()
        }
    }
    let mut results = [0usize; 4];
    for seed in 1..=72 {
        let mut g = game();
        g.set_random_seed(seed);
        let x = vanilla(&mut g);
        let a = named_a(&mut g, "Bonesplitter", "equipment");
        attach(&mut g, a, x);
        let i = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(i, A));
        let mut d = Piles(x, c.id == 74890, 0);
        pop(&mut g, &mut d);
        assert!(d.2 >= 1);
        results[usize::from(g.battlefield.contains(&x))
            + 2 * usize::from(g.battlefield.contains(&a))] += 1;
    }
    if c.id == 74890 {
        assert_eq!(results[0], 0);
        assert!(results[1..].iter().all(|&n| n > 0))
    } else {
        assert_eq!(results[1] + results[2], 0);
        assert!((10..=40).contains(&results[0]), "{results:?}")
    }
}
pub(super) fn run(c: &Case) {
    if matches!(c.id, 74888..=74890) {
        return piles(c);
    }
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            73790 => {
                let x = vanilla(&mut g);
                let t = vanilla(&mut g);
                let s = place(&mut g, &c.def, A);
                attach(&mut g, s, x);
                fund(&mut g, "1u");
                let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::SpecialAction(ironsmith::special_actions::SpecialAction::IgnoreAttachedRestriction{source_id,..}) if *source_id==s)).unwrap();
                act(&mut g, A, a, &mut Pick(if yes { x } else { t })).unwrap();
                clean(&mut g);
                assert_eq!(g.battlefield.contains(&s), !yes);
                assert_eq!(can(&g, A, s).is_some(), !yes)
            }
            73795 => {
                let s = place(&mut g, &c.def, A);
                let pt = (g.current_power(s), g.current_toughness(s));
                let d = CardDefinitionBuilder::new(CardId::new(), "No base stats")
                    .card_types(vec![T::Creature]);
                let d = if yes {
                    d.power_toughness(PowerToughness::fixed(4, 4))
                } else {
                    d
                };
                g.create_object_from_definition(&d.build(), A, G);
                refresh(&mut g);
                assert_eq!(g.current_name(s).unwrap(), "No base stats");
                assert_eq!(
                    (g.current_power(s), g.current_toughness(s)),
                    if yes { (Some(4), Some(4)) } else { pt }
                )
            }
            73928 => {
                let s = place(&mut g, &c.def, A);
                let x = named_a(&mut g, "Mind Flayer", "control");
                let y = fighter(&mut g, B, Subtype::Elf);
                let e = entry(&g, x, false, 0, vec![Target::Object(y)]);
                g.push_to_stack(e);
                resolve(&mut g, true);
                assert_eq!(g.current_controller(y), Some(A));
                change(&mut g, x, Modification::AddCardTypes(vec![T::Planeswalker]));
                g.add_counters(x, CounterType::Loyalty, 4).unwrap();
                let other = CardDefinitionBuilder::new(CardId::new(), "Other walker")
                    .card_types(vec![T::Planeswalker])
                    .loyalty(4)
                    .build();
                let w = place(&mut g, &other, A);
                // The delayed trigger asks for the planeswalkers at end step.
                let e = entry(&g, s, true, 0, vec![]);
                g.push_to_stack(e);
                resolve(&mut g, true);
                let mut q = TriggerQueue::new();
                TurnRunner::from_state_for_sync(State::EndStep)
                    .advance(&mut g, &mut q)
                    .unwrap();
                let chosen = if yes { x } else { w };
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(chosen)).unwrap();
                assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(chosen)]);
                resolve(&mut g, true);
                assert_eq!(g.is_phased_out(w), !yes);
                assert_eq!(g.is_phased_out(x), yes);
                assert_eq!(g.current_controller(y), Some(if yes { B } else { A }))
            }
            74069 => {
                let s = place(&mut g, &c.def, A);
                g.add_counters(s, CounterType::MinusZeroMinusOne, if yes { 4 } else { 3 })
                    .unwrap();
                let a = named_a(&mut g, "Bubbling Cauldron", "cost");
                let ac = can(&g, A, a).unwrap();
                act(&mut g, A, ac, &mut Pick(s)).unwrap();
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, 24);
            }
            74306 | 74307 => {
                let d = named("Tranquil Thicket", "tapped");
                if c.id == 74306 {
                    if yes {
                        place(&mut g, &c.def, A);
                    } else {
                        g.create_object_from_definition(&c.def, A, L);
                    }
                    let x = g.create_object_from_definition(&d, A, L);
                    let k = g.object(x).unwrap().stable_id;
                    let i = g.create_object_from_definition(
                        &named("Genesis Wave", "wave"),
                        A,
                        Zone::Stack,
                    );
                    g.object_mut(i).unwrap().x_value = Some(5);
                    g.push_to_stack(StackEntry::new(i, A).with_x(5));
                    pop(&mut g, &mut Many(false));
                    let y = g.find_object_by_stable_id(k).unwrap();
                    assert_eq!(g.battlefield.len(), 2);
                    if !yes {
                        assert!(g.is_tapped(y))
                    }
                } else {
                    place(&mut g, &c.def, A);
                    let i = g.create_object_from_definition(&d, A, H);
                    let k = g.object(i).unwrap().stable_id;
                    let mut h = g.clone();
                    let left = h
                        .move_object_with_etb_processing_with_initial_counters_with_dm(
                            i,
                            F,
                            vec![],
                            &mut Many(!yes),
                        )
                        .unwrap();
                    let right = g
                        .move_object_with_etb_processing_with_initial_counters_with_dm(
                            i,
                            F,
                            vec![],
                            &mut Many(yes),
                        )
                        .unwrap();
                    for outcome in [left, right] {
                        assert!(!outcome.pending);
                        assert!(outcome.programs.is_empty());
                    }
                    let y = g.find_object_by_stable_id(k).unwrap();
                    assert!(g.battlefield.contains(&y));
                    assert_ne!(
                        g.is_tapped(y),
                        h.is_tapped(h.find_object_by_stable_id(k).unwrap()),
                        "replacement choice"
                    );
                }
            }
            74322 => {
                let s = place(&mut g, &c.def, A);
                g.turn.active_player = if yes { A } else { B };
                g.turn.priority_player = Some(B);
                let x = g.create_object_from_definition(&named("Death Pulse", "cycling"), B, H);
                filler(&mut g, B, T::Land, L);
                g.player_mut(B).unwrap().mana_pool.add(ManaSymbol::Black, 3);
                let a = can(&g, B, x).unwrap();
                act(&mut g, B, a, &mut Pick(s)).unwrap();
                let mut q = drain(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(s)).unwrap();
                assert_eq!(g.stack.len(), 3);
                assert_eq!(g.stack[2].controller, if yes { B } else { A });
                resolve(&mut g, true);
                resolve(&mut g, true);
                assert_eq!(power(&g, s), if yes { 2 } else { 3 });
            }
            75116 => {
                let t = named("Ornithopter", "free");
                for _ in 0..5 {
                    g.create_object_from_definition(&t, A, L);
                }
                let s = enter(&mut g, &c.def);
                queue(&mut g, s, 1);
                pop(&mut g, &mut Many(false));
                assert_eq!(g.exile.len(), 1);
                fund(&mut g, if yes { "wugrwb" } else { "wugwb" });
                cast(&mut g, A, &named("Tidehollow Sculler", "gold"));
                if g.stack.len() == 1 {
                    let q = drain(&mut g);
                    assert_eq!(stack(&mut g, q, s), 1)
                }
                resolve(&mut g, true);
                assert_eq!(g.stack.len(), if yes { 2 } else { 1 });
                assert_eq!(g.exile.is_empty(), yes);
            }
            75205 => {
                let s = place(&mut g, &c.def, A);
                enter(&mut g, &body(2));
                queue(&mut g, s, 1);
                fund(&mut g, "2");
                pop(&mut g, &mut Many(false));
                if g.stack.is_empty() {
                    queue(&mut g, s, 1)
                }
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.counter_count(s, P), 0);
                if yes {
                    resolve(&mut g, true);
                    assert_eq!(g.counter_count(s, P), 2)
                } else {
                    g.stack.pop();
                    assert_eq!(g.counter_count(s, P), 0)
                }
            }
            75259 => {
                let x = vanilla(&mut g);
                let y = vanilla(&mut g);
                filler(&mut g, B, T::Land, L);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
                paid.pay_times(
                    c.def
                        .optional_costs
                        .iter()
                        .position(|v| v.kind == ironsmith_core::OptionalCostKind::Gift)
                        .unwrap(),
                    1,
                );
                g.set_chosen_player(s, B);
                g.object_mut(s).unwrap().optional_costs_paid = paid.clone();
                g.push_to_stack(
                    StackEntry::new(s, A)
                        .with_targets(vec![Target::Object(x)])
                        .with_chosen_player(Some(B))
                        .with_optional_costs_paid(paid),
                );
                if !yes {
                    remove(&mut g, x)
                }
                resolve(&mut g, true);
                assert_eq!(g.damage_on(y), if yes { 2 } else { 0 });
                assert_eq!(g.player(B).unwrap().hand.len(), usize::from(yes))
            }
            75270 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                filler(&mut g, A, T::Land, L);
                execute(&mut g, A, Effect::explore(Ch::SpecificObject(x)));
                queue(&mut g, s, 1);
                if !yes {
                    remove(&mut g, s)
                }
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, 23);
                assert_eq!(g.counter_count(x, P), 0);
                if yes {
                    assert_eq!(g.counter_count(s, P), 1)
                }
            }
            75288 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                if !yes {
                    remove(&mut g, x)
                }
                let q = go(&mut g, &[s]);
                targets(&mut g, q, s, usize::from(yes));
                if yes {
                    let mut h = g.clone();
                    resolve(&mut h, true);
                    assert_eq!(power(&h, s), 2);
                    remove(&mut g, x);
                    resolve(&mut g, true)
                }
                assert_eq!(power(&g, s), 1)
            }
            75289 => {
                let s = place(&mut g, &c.def, A);
                g.add_counters(s, CounterType::Time, 2).unwrap();
                let x = g.create_object_from_definition(&body(2), A, L);
                for _ in 0..2 {
                    filler(&mut g, A, T::Land, L);
                }
                upkeep(&mut g, s);
                if !yes {
                    remove(&mut g, s)
                }
                pop(&mut g, &mut Pick(x));
                assert_eq!(g.player(A).unwrap().library.len(), if yes { 2 } else { 3 });
            }
            75346 | 75349 => {
                let s = place(&mut g, &c.def, A);
                if yes {
                    execute(&mut g, A, Effect::gain_life(2))
                }
                last_ability(&mut g, s, vec![]);
                if !yes {
                    execute(&mut g, A, Effect::gain_life(2))
                }
                let x = g.create_object_from_definition(&named("Divination", "blue"), A, H);
                fund(&mut g, "u");
                assert_eq!(can(&g, A, x).is_some(), yes);
                assert_eq!(value(&g, x), 3);
            }
            75383 => {
                let x = named_a(&mut g, "Snapping Drake", "flyer");
                let y = vanilla(&mut g);
                go(&mut g, &[if yes { x } else { y }]);
                spell(&mut g, c, vec![]);
                assert_eq!(power(&g, x), if yes { 1 } else { 3 });
                assert_eq!(g.current_has_static_ability_id(x, K::Flying), !yes);
                cleanup(&mut g);
                assert!(g.current_has_static_ability_id(x, K::Flying));
                assert_eq!(power(&g, x), 3);
            }
            75412 => {
                place(&mut g, &c.def, A);
                let d = CardDefinitionBuilder::new(CardId::new(), "Observer")
                    .card_types(if yes {
                        vec![T::Planeswalker, T::Artifact]
                    } else {
                        vec![T::Planeswalker]
                    })
                    .loyalty(4)
                    .build();
                let x = enter(&mut g, &d);
                if !yes {
                    change(&mut g, x, Modification::AddCardTypes(vec![T::Artifact]))
                }
                assert_eq!(
                    g.counter_count(x, CounterType::Loyalty),
                    if yes { 5 } else { 4 }
                )
            }
            75432 => {
                let x = vanilla(&mut g);
                let y = vanilla(&mut g);
                let a = named_a(
                    &mut g,
                    if yes { "Rancor" } else { "Bonesplitter" },
                    "attach",
                );
                attach(&mut g, a, x);
                spell(&mut g, c, vec![]);
                assert_eq!(g.battlefield.contains(&x), yes);
                assert!(!g.battlefield.contains(&y))
            }
            75438 => {
                let x = vanilla(&mut g);
                if yes {
                    go(&mut g, &[x]);
                }
                fund(&mut g, "3ww");
                cast(&mut g, A, &c.def);
                resolve(&mut g, true);
                let s = *g.battlefield.last().unwrap();
                queue(&mut g, s, usize::from(yes))
            }
            75447 | 75451 => {
                let x = vanilla(&mut g);
                let y = vanilla(&mut g);
                grant(&mut g, x, S::shroud());
                let b = fighter(&mut g, B, Subtype::Elf);
                let z = vanilla(&mut g);
                go(&mut g, &[x, y]);
                block(&mut g, &[(b, y)]);
                harm(&mut g);
                clean(&mut g);
                assert!(!g.battlefield.contains(&y));
                spell(&mut g, c, vec![Target::Player(A)]);
                assert!(!g.battlefield.contains(&x));
                assert!(g.battlefield.contains(&z))
            }
            75515 => {
                let s = place(&mut g, &c.def, A);
                let x = named_a(&mut g, "Island", "land");
                let y = named_a(&mut g, "Forest", "land");
                assert!(can(&g, A, s).is_none() && mana(&g, A, s).is_none());
                if yes {
                    execute(&mut g, A, Effect::tap(Ch::SpecificObject(s)))
                }
                g.tap(x);
                g.tap(y);
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Untap);
                ironsmith::turn::execute_untap_step(&mut g);
                assert_eq!(
                    [x, y].iter().filter(|&&i| !g.is_tapped(i)).count(),
                    1 + usize::from(yes)
                );
            }
            75516 => {
                let x = vanilla(&mut g);
                let island = named_a(&mut g, "Snow-Covered Island", "snow");
                g.tap(island);
                go(&mut g, &[x]);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.object_mut(s).unwrap().x_value = Some(1);
                g.push_to_stack(
                    StackEntry::new(s, A)
                        .with_x(1)
                        .with_targets(vec![Target::Object(x)]),
                );
                if yes {
                    fund(&mut g, "1")
                }
                resolve(&mut g, true);
                block(&mut g, &[]);
                harm(&mut g);
                assert_eq!(life(&g), if yes { 20 } else { 17 });
                g.turn.step = Some(Step::EndCombat);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                while !g.stack.is_empty() {
                    resolve(&mut g, true)
                }
                assert_eq!(g.battlefield.contains(&x), yes);
            }
            75522 => {
                let x = vanilla(&mut g);
                spell(&mut g, c, vec![Target::Object(x)]);
                let s = *g.battlefield.last().unwrap();
                queue(&mut g, s, 1);
                if yes {
                    remove(&mut g, s)
                }
                assert!(!g.is_tapped(x));
                resolve(&mut g, true);
                assert!(g.is_tapped(x))
            }
            75527 => {
                let s = place(&mut g, &c.def, A);
                if yes {
                    change(&mut g, s, Modification::AddCardTypes(vec![T::Artifact]))
                }
                assert_eq!(
                    ironsmith::targeting::get_ward_costs(&g, s, B).len(),
                    1 + usize::from(yes)
                )
            }
            75545 => {
                struct Modes(usize, ObjectId);
                impl DecisionMaker for Modes {
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if c.description.to_lowercase().contains("mode") {
                            vec![self.0]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                        vec![Target::Object(self.1)]
                    }
                }
                let x = vanilla(&mut g);
                let s = g.create_object_from_definition(&c.def, A, H);
                fund(&mut g, "1ur");
                let a = can(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Modes(usize::from(yes), x)).unwrap();
                assert_eq!(
                    g.stack[0].chosen_modes.as_ref().unwrap(),
                    &vec![usize::from(yes)]
                );
                pop(&mut g, &mut Modes(usize::from(!yes), x));
                assert_eq!(g.is_tapped(x), !yes);
                assert_eq!(g.damage_on(x), if yes { 2 } else { 0 })
            }
            75585 => {
                let s = place(&mut g, &c.def, A);
                fighter(&mut g, A, Subtype::Elf);
                let x = vanilla(&mut g);
                if yes {
                    g.tap(x)
                }
                let a = can(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Pick(x)).unwrap();
                assert_eq!(g.stack[0].targets, [Target::Object(x)]);
                assert_eq!(hand(&g), 1);
                resolve(&mut g, true);
                assert!(!g.is_tapped(x))
            }
            75591 => {
                let s = place(&mut g, &c.def, A);
                assert!(g.current_has_subtype(s, Subtype::Merfolk));
                if yes {
                    last_ability(&mut g, s, vec![])
                }
                assert_eq!(g.current_has_subtype(s, Subtype::Merfolk), !yes);
                assert_eq!(g.current_has_subtype(s, Subtype::Human), yes);
                cleanup(&mut g);
                assert!(g.current_has_subtype(s, Subtype::Merfolk))
            }
            75600 => {
                let mut x = place(&mut g, &c.def, A);
                let mut s = enter(&mut g, &c.def);
                for _ in 0..if yes { 3 } else { 1 } {
                    aimed(&mut g, s, x);
                    let k = g.object(x).unwrap().stable_id;
                    resolve(&mut g, true);
                    let next = g.find_object_by_stable_id(k).unwrap();
                    assert_ne!(x, next);
                    x = s;
                    s = next;
                }
                aimed(&mut g, s, x);
                resolve(&mut g, false);
                assert!(g.battlefield.contains(&x));
                queue(&mut g, s, 0)
            }
            75615 => {
                let s = place(&mut g, &c.def, A);
                if yes {
                    place(&mut g, &named("Leyline of Sanctity", "hexproof"), B);
                }
                end(&mut g);
                assert_eq!(g.current_controller(s), Some(if yes { A } else { B }))
            }
            75618 => {
                let mut b = 0;
                for seed in 1..=48 {
                    let mut h = table(3);
                    h.set_random_seed(seed + u64::from(yes) * 48);
                    let s = place(&mut h, &c.def, A);
                    end(&mut h);
                    let p = h.current_controller(s).unwrap();
                    assert!(p == B || p == C);
                    b += usize::from(p == B)
                }
                assert!((9..=39).contains(&b), "{b}");
            }
            75643 | 75644 => {
                struct Type(bool);
                impl DecisionMaker for Type {
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if let Some(o) = c
                            .options
                            .iter()
                            .find(|o| o.legal && o.description == "Goblin")
                        {
                            self.0 = true;
                            vec![o.index]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                    fn decide_text(
                        &mut self,
                        _: &GameState,
                        _: &ironsmith::decisions::context::TextInputContext,
                    ) -> String {
                        self.0 = true;
                        "Goblin".to_string()
                    }
                }
                let x = vanilla(&mut g);
                let y = fighter(&mut g, B, Subtype::Goblin);
                grant(&mut g, y, S::hexproof());
                let z = fighter(&mut g, B, Subtype::Elf);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A));
                if yes {
                    change(&mut g, z, Modification::SetSubtypes(vec![Subtype::Goblin]))
                }
                let mut d = Type(false);
                pop(&mut g, &mut d);
                assert!(d.0);
                if !yes {
                    change(&mut g, z, Modification::SetSubtypes(vec![Subtype::Goblin]))
                }
                assert_eq!(
                    (power(&g, x), power(&g, y), power(&g, z)),
                    (0, 0, if yes { 0 } else { 3 })
                );
                let t = vanilla(&mut g);
                assert_eq!(power(&g, t), 3)
            }
            75653 => {
                let s = place(&mut g, &c.def, A);
                let x = fighter(&mut g, A, Subtype::Wraith);
                for _ in 0..8 {
                    filler(&mut g, A, T::Land, L);
                }
                let q = go(&mut g, &[x]);
                targets(&mut g, q, s, 1);
                set(&mut g, x, 5);
                assert_eq!(power(&g, x), 5);
                if yes {
                    remove(&mut g, x)
                }
                let before = g.exile.len(); // remove() itself exiles the attacker.
                resolve(&mut g, true);
                assert_eq!(g.exile.len() - before, 5, "Wraith removed before resolution={yes}");
                assert_eq!(g.player(A).unwrap().library.len(), 3);
            }
            75661 => {
                let x = vanilla(&mut g);
                let y = vanilla(&mut g);
                let z = vanilla(&mut g);
                let ids = if yes { vec![x, y, z] } else { vec![x, y] };
                go(&mut g, &ids);
                fund(&mut g, "r");
                let s = g.create_object_from_definition(&c.def, A, H);
                assert_eq!(can(&g, A, s).is_some(), yes);
                assert_eq!(value(&g, s), 4);
            }
            75663..=75665 => {
                let x = vanilla(&mut g);
                let y = fighter(&mut g, B, Subtype::Elf);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let ts = vec![Target::Object(x), Target::Object(y)];
                let r = reqs(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
                let mut e = StackEntry::new(s, A);
                e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
                e.targets = ts;
                g.push_to_stack(e);
                fund(&mut g, "1");
                if yes {
                    g.player_mut(B)
                        .unwrap()
                        .mana_pool
                        .add(ManaSymbol::Colorless, 1)
                }
                resolve(&mut g, true);
                assert_eq!(hand(&g), 1);
                assert_eq!(g.battlefield.contains(&y), yes);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
                assert_eq!(g.player(B).unwrap().mana_pool.total(), 0);
            }
            75673 => {
                let x = vanilla(&mut g);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let ts = vec![Target::Object(x), Target::Player(B)];
                let m = vec![2, 3];
                let r = reqs(
                    &g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(s),
                    Some(&m),
                );
                let mut e = StackEntry::new(s, A).with_chosen_modes(Some(m));
                e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
                e.targets = ts;
                g.push_to_stack(e);
                if yes {
                    remove(&mut g, x)
                }
                resolve(&mut g, true);
                assert_eq!(life(&g), 18);
                assert_eq!(g.player(A).unwrap().life, 22);
                if !yes {
                    assert_eq!(power(&g, x), 0)
                }
            }
            75691 => {
                let s = place(&mut g, &c.def, A);
                let x = place(&mut g, &body(12), B);
                go(&mut g, &[s]);
                let q = block(&mut g, &[(x, s)]);
                targets(&mut g, q, s, 1);
                resolve(&mut g, true);
                harm(&mut g);
                assert_eq!(g.counter_count(s, CounterType::MinusOneMinusOne), 12);
                assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 0);
                assert!(g.damage_on(x) > 0)
            }
            75721 => {
                struct ColorChoice(bool);
                impl DecisionMaker for ColorChoice {
                    fn decide_number(
                        &mut self,
                        _: &GameState,
                        _: &ironsmith::decisions::context::NumberContext,
                    ) -> u32 {
                        1
                    }
                    fn decide_colors(
                        &mut self,
                        g: &GameState,
                        c: &ironsmith::decisions::context::ColorsContext,
                    ) -> Vec<ironsmith::Color> {
                        assert_eq!(hand(g), 0);
                        self.0 = true;
                        vec![ironsmith::Color::Blue; c.count as usize]
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        assert_eq!(hand(g), 0);
                        if let Some(o) = c.options.iter().find(|o| {
                            o.legal && o.description.to_ascii_lowercase().contains("blue")
                        }) {
                            self.0 = true;
                            return vec![o.index];
                        }
                        First.decide_options(g, c)
                    }
                }
                let s = place(&mut g, &c.def, A);
                filler(&mut g, A, T::Land, L);
                fund(&mut g, "1");
                let a = mana(&g, A, s).unwrap();
                let mut dm = ColorChoice(false);
                let LegalAction::ActivateManaAbility { ability_index, .. } = a else {
                    unreachable!()
                };
                ironsmith::special_actions::perform_activate_mana_ability(
                    &mut g,
                    A,
                    s,
                    ability_index,
                    &mut dm,
                )
                .unwrap();
                assert!(dm.0);
                assert_eq!(hand(&g), 0);
                if g.stack.is_empty() {
                    queue(&mut g, s, 1)
                }
                resolve(&mut g, true);
                assert_eq!(hand(&g), 1)
            }
            75739 => {
                let s = place(&mut g, &c.def, A);
                let x = named_a(&mut g, "Winding Constrictor", "replacement");
                if yes {
                    attach(&mut g, s, x)
                }
                execute(&mut g, A, Effect::put_counters(P, 1, Ch::SpecificObject(x)));
                assert_eq!(g.counter_count(x, P), 2);
                fund(&mut g, "u");
                cast(&mut g, A, &named("Opt", "spell"));
                assert_eq!(g.stack.len(), if yes { 3 } else { 1 });
            }
            75783 | 75784 => {
                let s = place(&mut g, &c.def, A);
                let y = fighter(&mut g, B, Subtype::Elf);
                let mut q = go(&mut g, &[s]);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(y)).unwrap();
                assert_eq!(g.stack[0].targets, [Target::Object(y)]);
                g.create_object_from_definition(&named("Divination", "discard"), A, H);
                if yes {
                    fund(&mut g, "1r")
                }
                assert_eq!(hand(&g), 1);
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if yes { 2 } else { 0 }
                );
                pop(&mut g, &mut Many(false));
                assert_eq!(
                    hand(&g),
                    usize::from(!yes),
                    "mana available={yes}, damage={}",
                    g.damage_on(y)
                );
                assert_eq!(g.damage_on(y), if yes { 3 } else { 0 })
            }
            75810 => {
                fund(&mut g, "4g");
                let s = g.create_object_from_definition(&c.def, A, H);
                assert!(can(&g, A, s).is_none());
                let x = vanilla(&mut g);
                let a = can(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Pick(x)).unwrap();
                assert_eq!(g.stack[0].targets, [Target::Object(x)]);
                resolve(&mut g, true);
                let aura = *g.battlefield.last().unwrap();
                queue(&mut g, aura, 1);
                resolve(&mut g, true);
                assert_eq!(power(&g, x), 5);
                assert_eq!(power(&g, token(&g, Subtype::Wolf)), 2);
            }
            75814 => {
                let x = named_a(
                    &mut g,
                    if yes {
                        "Mentor of the Meek"
                    } else {
                        "Garruk's Packleader"
                    },
                    "observer",
                );
                let s = enter(&mut g, &c.def);
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                let t = token(&g, Subtype::Wolf);
                assert_eq!(power(&g, t), 3);
                queue(&mut g, x, usize::from(yes))
            }
            75829 => {
                let y = filler(&mut g, A, T::Land, F);
                g.tap(y);
                fund(&mut g, "91");
                cast(&mut g, A, &c.def);
                resolve(&mut g, true);
                let s = *g.battlefield.last().unwrap();
                aimed(&mut g, s, y);
                set(&mut g, s, 5);
                if yes {
                    remove(&mut g, s)
                }
                resolve(&mut g, true);
                assert_eq!(power(&g, y), 5);
                assert!(g.current_has_subtype(y, Subtype::Treefolk));
                assert!(!g.is_tapped(y));
            }
            75860 => {
                if yes {
                    named_a(&mut g, "Maskwood Nexus", "all");
                }
                filler(&mut g, A, T::Land, L);
                let s = enter(&mut g, &c.def);
                assert_eq!(g.current_has_subtype(s, Subtype::Beast), yes);
                queue(&mut g, s, usize::from(yes));
                if yes {
                    resolve(&mut g, true);
                    assert_eq!(hand(&g), 1)
                }
            }
            75862 => {
                let t = g.create_token_object_from_definition(&body(1), A, F);
                g.move_object_by_effect(t, G).unwrap();
                clean(&mut g);
                let s = enter(&mut g, &c.def);
                queue(&mut g, s, 1);
                if yes {
                    g.move_object_by_effect(s, G).unwrap();
                }
                resolve(&mut g, true);
                assert_eq!(hand(&g), usize::from(yes))
            }
            75939 => {
                let s = g.create_object_from_definition(&c.def, A, F);
                let x = if yes {
                    filler(&mut g, A, T::Artifact, F)
                } else {
                    g.create_object_from_definition(&body(2), A, F)
                };
                let a = can(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Many(false)).unwrap();
                assert!(g.is_tapped(x) && g.is_tapped(s));
                resolve(&mut g, true);
                assert_eq!(g.counter_count(s, P), 1)
            }
            75952..=75954 => {
                struct Quell(&'static str, Vec<PlayerId>, bool);
                impl DecisionMaker for Quell {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if let Some(o) = c
                            .options
                            .iter()
                            .find(|o| o.legal && o.description.eq_ignore_ascii_case(self.0))
                        {
                            self.2 = true;
                            vec![o.index]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        assert_eq!(g.battlefield.len(), 7);
                        self.1.push(c.player);
                        vec![c.candidates.iter().find(|a| a.legal).unwrap().id]
                    }
                }
                g = table(3);
                let s = place(&mut g, &c.def, A);
                for p in [A, B, C] {
                    for _ in 0..2 {
                        filler(&mut g, p, T::Artifact, F);
                    }
                }
                upkeep(&mut g, s);
                assert!(g.stack[0].targets.is_empty());
                let mut d = Quell(if yes { "Artifact" } else { "Instant" }, vec![], false);
                pop(&mut g, &mut d);
                assert!(d.2);
                assert_eq!(g.battlefield.len(), if yes { 4 } else { 7 });
                if yes {
                    assert_eq!(d.1, [A, B, C])
                }
            }
            75965 | 75966 => {
                let x = vanilla(&mut g);
                let y = vanilla(&mut g);
                g.tap(y);
                g.turn_store.main_phases_started_this_turn = 1;
                go(&mut g, &[x]);
                g.turn.phase = Phase::NextMain;
                g.mark_main_phase_started();
                g.turn.step = None;
                g.combat = None;
                spell(&mut g, c, vec![]);
                assert!(g.is_tapped(x));
                let mut r = TurnRunner::from_state_for_sync(State::NextMainPriority);
                let mut q = TriggerQueue::new();
                r.advance(&mut g, &mut q).unwrap();
                assert_eq!(r.state().sync_name(), State::BeginCombat.sync_name());
                r.advance(&mut g, &mut q).unwrap();
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                while !g.stack.is_empty() {
                    resolve(&mut g, true)
                }
                assert!(!g.is_tapped(x));
                assert!(g.is_tapped(y));
                if yes {
                    go(&mut g, &[x]);
                } else {
                    go(&mut g, &[]);
                }
                assert_eq!(g.is_tapped(x), yes);
            }
            75976 => {
                let x = g.create_object_from_definition(&c.def, A, G);
                let k = g.object(x).unwrap().stable_id;
                fund(&mut g, "wubrg");
                pay(&mut g, x);
                assert!(!g.stack[0].is_ability);
                if yes {
                    let t = g.stack[0].object_id;
                    let y = g.create_object_from_definition(
                        &named("Counterspell", "counter"),
                        B,
                        Zone::Stack,
                    );
                    g.push_to_stack(StackEntry::new(y, B).with_targets(vec![Target::Object(t)]));
                }
                resolve(&mut g, true);
                assert!(g.stack.is_empty());
                let i = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.player(A).unwrap().graveyard.contains(&i), yes);
                assert_eq!(g.battlefield.contains(&i), !yes)
            }
            75977 => {
                struct Bottom(bool, bool);
                impl DecisionMaker for Bottom {
                    fn decide_order(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::OrderContext,
                    ) -> Vec<ObjectId> {
                        assert_eq!(c.player, A);
                        assert_eq!(c.items.len(), 2);
                        self.1 = true;
                        let mut ids: Vec<_> = c.items.iter().map(|i| i.0).collect();
                        if self.0 {
                            ids.reverse()
                        }
                        ids
                    }
                }
                for n in ["Forest", "Island", "Swamp"] {
                    named_a(&mut g, n, "domain");
                }
                for t in [T::Land, T::Creature, T::Artifact] {
                    filler(&mut g, A, t, L);
                }
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A));
                let mut dm = Bottom(yes, false);
                let mut h = g.clone();
                pop(&mut g, &mut dm);
                pop(&mut h, &mut Bottom(!yes, false));
                assert!(dm.1);
                assert_eq!(hand(&g), 1);
                assert_eq!(
                    g.player(A).unwrap().library[0],
                    h.player(A).unwrap().library[1]
                )
            }
            75994 | 75995 => {
                let s = place(&mut g, &c.def, A);
                let d = CardDefinitionBuilder::new(CardId::new(), "Bot")
                    .card_types(vec![T::Artifact, T::Creature])
                    .subtypes(vec![Subtype::Construct])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build();
                let x = g.create_token_object_from_definition(&d, A, F);
                if yes {
                    g.tap(x);
                    g.add_counters(x, P, 1).unwrap();
                    set(&mut g, x, 4)
                }
                last_ability(&mut g, s, vec![Target::Object(x)]);
                let y = *g
                    .battlefield
                    .iter()
                    .find(|&&i| i != x && g.current_has_subtype(i, Subtype::Construct))
                    .unwrap();
                assert_eq!(power(&g, y), 2);
                assert_eq!(g.counter_count(y, P), 0);
                assert!(!g.is_tapped(y));
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&i| g.current_has_subtype(i, Subtype::Map))
                        .count(),
                    1
                )
            }
            74070 => {
                let s = place(&mut g, &c.def, A);
                let t = fighter(&mut g, if yes { B } else { A }, Subtype::Wall);
                let nonwall = fighter(&mut g, A, Subtype::Bear);
                let mut wall_legal = vec![];
                // Run both spells before comparing. Select the Wall-only mode of the modal spell.
                for modal in [false, true] {
                    let d = if modal {
                        ironsmith_compiler_runtime::compile_to_runtime_definition("Wall choice","Mana cost: {R}\nType: Instant\nChoose one —\n• Destroy target Wall.\n• Tap target creature.",false).unwrap()
                    } else {
                        named("Word of Blasting", "restricted")
                    };
                    let x = g.create_object_from_definition(&d, A, Zone::Stack);
                    let modes = [0usize];
                    refresh(&mut g);
                    let r = reqs(
                        &g,
                        d.spell_effect.as_ref().unwrap(),
                        A,
                        Some(x),
                        modal.then_some(&modes[..]),
                    );
                    assert!(r[0].legal_targets.contains(&Target::Object(t)));
                    assert!(!r[0].legal_targets.contains(&Target::Object(nonwall)));
                    wall_legal.push(r[0].legal_targets.contains(&Target::Object(s)));
                    if modal {
                        let unrestricted =
                            reqs(&g, d.spell_effect.as_ref().unwrap(), A, Some(x), Some(&[1]));
                        assert!(
                            unrestricted[0]
                                .legal_targets
                                .contains(&Target::Object(nonwall))
                        );
                        assert!(unrestricted[0].legal_targets.contains(&Target::Object(s)));
                    }
                }
                assert_eq!(
                    wall_legal,
                    vec![false, true],
                    "Word of Blasting vs. the chosen Wall mode"
                )
            }
            75300 | 75308 => {
                struct Burn(ObjectId, ObjectId, bool, bool);
                impl DecisionMaker for Burn {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        self.3 && c.can_accept
                    }
                    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                        if self.2 {
                            vec![Target::Object(self.0)]
                        } else {
                            vec![Target::Object(self.0), Target::Object(self.1)]
                        }
                    }
                    fn decide_distribute(
                        &mut self,
                        _: &GameState,
                        _: &ironsmith::decisions::context::DistributeContext,
                    ) -> Vec<(Target, u32)> {
                        vec![(Target::Object(self.0), 1), (Target::Object(self.1), 1)]
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if self.3
                            && let Some(o) = c.options.iter().find(|o| {
                                o.legal && o.description.to_lowercase().contains("kicker")
                            })
                        {
                            return vec![o.index];
                        }
                        First.decide_options(g, c)
                    }
                }
                let s = place(&mut g, &c.def, A);
                last_ability(&mut g, s, vec![Target::Player(A)]);
                let x = vanilla(&mut g);
                let y = vanilla(&mut g);
                let kicked = c.id == 75308 && yes;
                let i = g.create_object_from_definition(
                    &named(
                        if c.id == 75308 {
                            "Burst Lightning"
                        } else {
                            "Chandra's Pyrohelix"
                        },
                        "burn",
                    ),
                    A,
                    H,
                );
                fund(&mut g, if kicked { "4r" } else { "1r" });
                let a = can(&g, A, i).unwrap();
                let mut d = Burn(x, y, c.id == 75308, kicked);
                act(&mut g, A, a, &mut d).unwrap();
                if g.stack.len() == 1 {
                    let mut q = drain(&mut g);
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                }
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, false);
                assert_eq!(g.stack.len(), 2);
                assert!(!g.stack[1].is_ability);
                if c.id == 75300 {
                    assert_eq!(
                        g.stack[1].target_distributions[0].allocations,
                        g.stack[0].target_distributions[0].allocations
                    );
                    assert_eq!(g.stack[1].target_distributions[0].allocations.len(), 2);
                }
                resolve(&mut g, true);
                assert_eq!(
                    g.damage_on(x),
                    if c.id == 75300 {
                        1
                    } else if kicked {
                        4
                    } else {
                        2
                    }
                );
            }
            75658 => {
                let s = place(&mut g, &c.def, A);
                let d = named("Opt", "blue");
                if yes {
                    let artifact = place(&mut g, &named("Isochron Scepter", "copy"), B);
                    let x = g.create_object_from_definition(&d, B, X);
                    g.add_exiled_with_source_link(artifact, x);
                    g.imprint_card(artifact, x);
                    let e = entry(&g, artifact, true, 0, vec![]);
                    g.push_to_stack(e);
                    resolve(&mut g, true);
                } else {
                    let x = g.create_object_from_definition(&d, B, Zone::Stack);
                    g.push_to_stack(StackEntry::new(x, B));
                    execute(&mut g, B, Effect::copy_spell(Ch::SpecificObject(x)))
                }
                let q = drain(&mut g);
                assert_eq!(count(&q, s), usize::from(yes));
                if yes {
                    assert_eq!(stack(&mut g, q, s), 1);
                    resolve(&mut g, true);
                    assert_eq!(g.counter_count(s, P), 1)
                }
            }
            _ => unreachable!(),
        }
    }
}
