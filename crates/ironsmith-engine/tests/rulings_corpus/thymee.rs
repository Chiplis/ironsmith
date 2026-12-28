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
use ironsmith::{AbilityKind, static_abilities::StaticAbilityId as K};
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
    game_loop::extract_target_requirements_from_program_with_modes as reqs,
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
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) {
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(ts));
    resolve(g, true);
}
use ironsmith::OptionalCostsPaid;
fn step(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.phase = Phase::Beginning;
    g.turn.active_player = p;
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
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
fn attempt(g: &mut GameState, x: ObjectId, d: &mut impl DecisionMaker) {
    let a = can(g, A, x).unwrap();
    act(g, A, a, d).unwrap()
}
fn put(g: &mut GameState, n: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&named(n, "helper"), p, z)
}
fn hit(g: &mut GameState, x: ObjectId) -> TriggerQueue {
    go(g, &[x]);
    block(g, &[]);
    harm(g)
}
fn ping(g: &mut GameState, x: ObjectId, y: ObjectId) {
    g.push_to_stack(StackEntry::ability(
        x,
        A,
        vec![Effect::deal_damage(1, Ch::SpecificObject(y))],
    ));
    resolve(g, true)
}
fn more(g: &mut GameState, d: &mut impl DecisionMaker) {
    let mut q = drain(g);
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap()
}
fn wort(c: &Case, yes: bool) {
    struct Conspire {
        goal: usize,
        paid: usize,
        s: ObjectId,
        other: ObjectId,
    }
    impl DecisionMaker for Conspire {
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            if c.can_accept && self.paid < self.goal {
                self.paid += 1;
                true
            } else {
                false
            }
        }
        fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            let picks: Vec<_> = c
                .options
                .iter()
                .filter(|o| o.legal && o.description.to_lowercase().contains("conspire"))
                .map(|o| o.index)
                .take(self.goal - self.paid)
                .collect();
            if !picks.is_empty() {
                self.paid += picks.len();
                picks
            } else if c.min == 0
                && c.options
                    .iter()
                    .any(|o| o.description.to_lowercase().contains("conspire"))
            {
                vec![]
            } else if c
                .options
                .iter()
                .any(|o| o.description.to_lowercase().contains("conspire"))
                && c.min == 1
            {
                c.options
                    .iter()
                    .find(|o| o.legal && !o.description.to_lowercase().contains("conspire"))
                    .map_or_else(|| First.decide_options(g, c), |o| vec![o.index])
            } else {
                First.decide_options(g, c)
            }
        }
        fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
            let r = &c.requirements[0];
            if r.max_targets == Some(2) {
                vec![Target::Player(B), Target::Object(self.other)]
            } else {
                vec![Target::Player(B)]
            }
        }
        fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
            let mut v: Vec<_> = c
                .candidates
                .iter()
                .filter(|a| a.legal)
                .map(|a| a.id)
                .collect();
            v.sort_by_key(|&x| if c.min == 1 { x != self.s } else { x == self.s });
            v.truncate(c.min);
            v
        }
        fn decide_distribute(
            &mut self,
            _: &GameState,
            _: &ironsmith::decisions::context::DistributeContext,
        ) -> Vec<(Target, u32)> {
            vec![(Target::Player(B), 1), (Target::Object(self.other), 1)]
        }
    }
    let mut g = game();
    let s = place(&mut g, &c.def, A);
    let mut others = vec![];
    for _ in 0..4 {
        others.push(named_a(&mut g, "Raging Goblin", "red"));
    }
    let (n, cost, z) = match c.id {
        76028 => ("Burn Trail", "3r", H),
        76029 => ("Chandra's Pyrohelix", "1r", H),
        76032 => ("Firebolt", "4r", G),
        _ => ("Fling", "1r", H),
    };
    let x = put(&mut g, n, A, z);
    fund(&mut g, cost);
    let goal = if yes {
        if c.id == 76028 { 2 } else { 1 }
    } else {
        usize::from(c.id == 76028)
    };
    let mut d = Conspire {
        goal,
        paid: 0,
        s,
        other: others[0],
    };
    attempt(&mut g, x, &mut d);
    more(&mut g, &mut d);
    assert_eq!(others.iter().filter(|&&i| g.is_tapped(i)).count(), 2 * goal);
    if c.id == 76033 {
        assert!(!g.battlefield.contains(&s));
        assert_eq!(g.stack.len(), 1)
    } else {
        assert_eq!(g.stack.len(), 1 + goal);
        if yes && c.id == 76029 {
            resolve(&mut g, false);
            assert_eq!(
                g.stack[1].target_distributions[0].allocations,
                g.stack[0].target_distributions[0].allocations
            )
        }
    }
}
fn wyll(c: &Case, yes: bool) {
    let mut g = game();
    let x = place(&mut g, &body(20), A);
    let n = match c.id {
        76175 => "Holy Strength",
        76176 => "Fireball",
        76177 => "Winterflame",
        76179 => "Burst Lightning",
        _ => "Shock",
    };
    let d = named(n, "original");
    let i = g.create_object_from_definition(&d, B, Zone::Stack);
    let mut e = StackEntry::new(i, B).with_targets(vec![Target::Object(x)]);
    let damage = match c.id {
        76175 => {
            named_a(&mut g, "Parallel Lives", "tokens");
            0
        }
        76176 => {
            let n = if yes { 5 } else { 3 };
            g.object_mut(i).unwrap().x_value = Some(n);
            e = e.with_x(n);
            n
        }
        76177 => {
            e = e.with_chosen_modes(Some(vec![usize::from(yes)]));
            if yes { 2 } else { 0 }
        }
        76179 => {
            let mut paid = OptionalCostsPaid::from_costs(&d.optional_costs);
            if yes {
                paid.pay_times(0, 1)
            }
            g.object_mut(i).unwrap().optional_costs_paid = paid.clone();
            e = e.with_optional_costs_paid(paid);
            if yes { 4 } else { 2 }
        }
        _ => 2,
    };
    g.push_to_stack(e);
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(i)]));
    resolve(&mut g, false);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[0].controller, B);
    assert_eq!(g.stack[1].controller, A);
    if c.id == 76177 {
        assert_eq!(g.stack[0].chosen_modes, g.stack[1].chosen_modes);
    }
    resolve(&mut g, true);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.damage_on(x), damage);
    if c.id == 76175 {
        assert_eq!(g.battlefield.len(), 3);
        let t = *g.battlefield.last().unwrap();
        assert_eq!(g.current_controller(t), Some(A));
        assert_eq!(g.object(t).unwrap().kind, ironsmith::ObjectKind::Token)
    }
    if c.id == 76177 {
        assert_eq!(g.is_tapped(x), !yes)
    }
}
pub(super) fn run(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        for f in &c.faces {
            g.register_linked_face_definition(f);
        }
        match c.id {
            76028 | 76029 | 76032 | 76033 => wort(c, yes),
            76050 => {
                let a = filler(&mut g, A, T::Artifact, F);
                let b = vanilla(&mut g);
                let e = filler(&mut g, B, T::Enchantment, F);
                let keep = place(&mut g, &body(2), A);
                g.player_mut(A).unwrap().energy_counters = 3;
                let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(x, A).with_x(0));
                resolve(&mut g, yes);
                assert_eq!(g.player(A).unwrap().energy_counters, 3);
                for t in [a, b, e] {
                    assert!(
                        !g.battlefield.contains(&t),
                        "zero-value permanent still present {t:?}, chose payment {yes}"
                    );
                }
                assert!(g.battlefield.contains(&keep))
            }
            76061 => {
                struct Targets(ObjectId, ObjectId, ObjectId);
                impl DecisionMaker for Targets {
                    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                        let v = &c.requirements[0].legal_targets;
                        assert!(!v.contains(&Target::Object(self.0)));
                        for t in [
                            Target::Object(self.1),
                            Target::Object(self.2),
                            Target::Player(A),
                            Target::Player(B),
                        ] {
                            assert!(v.contains(&t));
                        }
                        vec![Target::Player(B)]
                    }
                }
                let s = place(&mut g, &c.def, A);
                let x = fighter(&mut g, A, Subtype::Dinosaur);
                let y = vanilla(&mut g);
                let w = filler(&mut g, B, if yes { T::Battle } else { T::Planeswalker }, F);
                ping(&mut g, y, x);
                let mut q = drain(&mut g);
                assert_eq!(count(&q, s), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Targets(x, y, w)).unwrap();
                resolve(&mut g, true);
                assert_eq!(life(&g), 19)
            }
            76081 | 76082 => {
                let s = place(&mut g, &c.def, A);
                let x = fighter(&mut g, A, Subtype::Wolf);
                let y = fighter(&mut g, B, Subtype::Wolf);
                refresh(&mut g);
                assert!(g.current_has_static_ability_id(x, K::Deathtouch));
                assert!(!g.current_has_static_ability_id(y, K::Deathtouch));
                ping(&mut g, x, y);
                remove(&mut g, if yes { s } else { x });
                clean(&mut g);
                assert!(!g.battlefield.contains(&y))
            }
            76083 => {
                struct Discard(usize);
                impl DecisionMaker for Discard {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        self.0 == 1 && c.can_accept
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if let Some(o) = c.options.iter().find(|o| {
                            o.legal
                                && o.description.to_lowercase().contains("artifact")
                                    == (self.0 == 1)
                        }) {
                            vec![o.index]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                    fn decide_objects(
                        &mut self,
                        _: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        assert_eq!(c.player, B);
                        c.candidates
                            .iter()
                            .filter(|a| a.legal)
                            .map(|a| a.id)
                            .take(self.0)
                            .collect()
                    }
                }
                for _ in 0..2 {
                    filler(&mut g, B, T::Artifact, H);
                }
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Player(B)]));
                pop(&mut g, &mut Discard(if yes { 2 } else { 1 }));
                assert_eq!(
                    g.player(B).unwrap().graveyard.len(),
                    if yes { 2 } else { 1 }
                )
            }
            76087 => {
                let t = put(&mut g, if yes { "Opt" } else { "Raging Goblin" }, A, L);
                let k = g.object(t).unwrap().stable_id;
                filler(&mut g, A, T::Land, L);
                spell(&mut g, c, vec![]);
                let x = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&x));
                assert!(can(&g, A, x).is_none());
                fund(&mut g, "ur");
                assert!(can(&g, A, x).is_some());
                ready(&mut g);
                assert_eq!(can(&g, A, x).is_some(), yes)
            }
            76109 | 76111 | 76112 => {
                let s = place(&mut g, &c.def, A);
                let impossible = c.id == 76109 && yes;
                let t = put(
                    &mut g,
                    if impossible {
                        "Disenchant"
                    } else {
                        "Divination"
                    },
                    B,
                    G,
                );
                let k = g.object(t).unwrap().stable_id;
                for _ in 0..2 {
                    filler(&mut g, A, T::Land, L);
                }
                let mut q = hit(&mut g, s);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(t)).unwrap();
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
                assert_eq!(g.stack.len(), usize::from(!impossible));
                if impossible {
                    assert!(g.player(B).unwrap().graveyard.contains(&t))
                } else {
                    let counter = c.id == 76111 && yes;
                    if counter {
                        let x = g.stack[0].object_id;
                        let z = put(&mut g, "Counterspell", B, Zone::Stack);
                        g.push_to_stack(
                            StackEntry::new(z, B).with_targets(vec![Target::Object(x)]),
                        );
                    }
                    resolve(&mut g, true);
                    assert_eq!(hand(&g), if counter { 0 } else { 2 });
                    assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()))
                }
            }
            76121 => {
                struct Encode(ObjectId, bool);
                impl DecisionMaker for Encode {
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        assert!(!c.candidates.iter().any(|a| a.legal && a.id == self.0));
                        let t = c
                            .candidates
                            .iter()
                            .find(|a| a.legal && g.current_has_card_type(a.id, T::Creature))
                            .unwrap();
                        self.1 = true;
                        vec![t.id]
                    }
                    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
                        true
                    }
                }
                let a = filler(&mut g, A, if yes { T::Land } else { T::Artifact }, F);
                let x = g.create_object_from_definition(&body(2), A, G);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
                let _second = vanilla(&mut g);
                let mut d = Encode(a, false);
                pop(&mut g, &mut d);
                assert!(d.1);
                assert_eq!(g.exile.len(), 1)
            }
            76132 | 76133 => {
                struct Manifest(ObjectId, bool, bool);
                impl DecisionMaker for Manifest {
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        if c.candidates.iter().any(|a| a.id == self.0 && a.legal) {
                            assert_eq!(c.player, A);
                            self.1 = true;
                            vec![self.0]
                        } else {
                            First.decide_objects(g, c)
                        }
                    }
                    fn view_cards(
                        &mut self,
                        _: &GameState,
                        _: PlayerId,
                        cards: &[ObjectId],
                        ctx: &ironsmith::decisions::context::ViewCardsContext,
                    ) {
                        if ctx.public && cards.contains(&self.0) {
                            self.2 = true
                        }
                    }
                }
                if c.id == 76132 {
                    named_a(&mut g, "Courser of Kruphix", "reveal");
                }
                let x = filler(&mut g, A, T::Artifact, L);
                let y = filler(&mut g, A, T::Land, L);
                let t = if yes { x } else { y };
                let k = g.object(t).unwrap().stable_id;
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A));
                let mut dm = Manifest(t, false, false);
                pop(&mut g, &mut dm);
                let new = g.find_object_by_stable_id(k).unwrap();
                assert!(dm.1 && g.is_face_down(new));
                assert!(!g.physical_card_viewable_by(new, B));
                assert_eq!(g.player(A).unwrap().library.len(), 1);
                if c.id == 76133 {
                    assert!(!dm.2)
                } else {
                    assert!(
                        g.player(A)
                            .unwrap()
                            .library
                            .contains(&if yes { y } else { x })
                    )
                }
            }
            76161 => {
                let s = place(&mut g, &c.def, A);
                let p = if yes { A } else { B };
                g.turn.active_player = p;
                g.player_mut(p).unwrap().mana_pool.add(ManaSymbol::Green, 1);
                cast(&mut g, p, &named("Llanowar Elves", "green"));
                more(&mut g, &mut First);
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[1].object_id, s);
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, 21)
            }
            76162 => {
                let s = place(&mut g, &c.def, A);
                g.move_object_by_effect(s, G).unwrap();
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.len(), 2);
                for k in [K::Deathtouch, K::Lifelink] {
                    assert_eq!(
                        g.battlefield
                            .iter()
                            .filter(|&&x| g.current_has_static_ability_id(x, k))
                            .count(),
                        1
                    )
                }
                for &x in &g.battlefield {
                    assert_ne!(
                        g.current_has_static_ability_id(x, K::Deathtouch),
                        g.current_has_static_ability_id(x, K::Lifelink)
                    )
                }
            }
            76167 | 76170 => {
                g = table(3);
                for p in [B, C] {
                    g.player_mut(p).unwrap().poison_counters = if yes { 3 } else { 2 };
                }
                let observer=ironsmith_compiler_runtime::compile_to_runtime_definition("Entry observer","Type: Enchantment\nWhenever one or more creatures you control enter, you gain 1 life.",false).unwrap();
                let w = place(&mut g, &observer, A);
                let s = g.create_object_from_definition(&c.def, A, if yes { G } else { H });
                fund(&mut g, "9gg");
                pay(&mut g, s);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.len(), if yes { 4 } else { 2 });
                for &x in &g.battlefield {
                    if x != w {
                        assert_eq!(power(&g, x), if yes { 10 } else { 6 })
                    }
                }
                queue(&mut g, w, if yes { 2 } else { 1 });
            }
            76172 => {
                let x = vanilla(&mut g);
                fund(&mut g, "4gg");
                let s = g.create_object_from_definition(&c.def, A, H);
                assert!(can(&g, A, s).is_none());
                let t = named_a(&mut g, "Llanowar Elves", "green");
                attempt(&mut g, s, &mut Pick(t));
                assert_eq!(g.stack[0].targets, [Target::Object(t)]);
                resolve(&mut g, true);
                let a = *g.battlefield.last().unwrap();
                let mut invalid = g.clone();
                // The low-level attachment setter can bypass target validation.
                invalid.attach_object_to_target(a, AttachmentTarget::Object(x));
                clean(&mut invalid);
                assert!(
                    !invalid.battlefield.contains(&a)
                        || invalid.object(a).unwrap().attached_to
                            != Some(AttachmentTarget::Object(x))
                );
                if yes {
                    change(
                        &mut g,
                        t,
                        Modification::SetColors(ironsmith::ColorSet::BLUE),
                    );
                    clean(&mut g);
                    assert!(!g.battlefield.contains(&a))
                }
            }
            76174 | 76175 | 76176 | 76177 | 76179 => wyll(c, yes),
            76198..=76202 => {
                let s = place(&mut g, &c.def, A);
                let card = match c.id {
                    76199 => "Shock",
                    76201 => "Raging Goblin",
                    76202 => "Fling",
                    _ => "Opt",
                };
                let next = filler(&mut g, B, T::Land, L);
                let t = put(&mut g, card, B, L);
                let b = put(&mut g, "Opt", B, H);
                g.player_mut(B).unwrap().mana_pool.add(ManaSymbol::Blue, 1);
                upkeep(&mut g, s);
                g.turn.priority_player = Some(B);
                assert!(can(&g, B, b).is_some());
                assert!(
                    !g.effect_store
                        .grant_registry
                        .grants_private_library_top_view_of(&g, A, B)
                );
                resolve(&mut g, true);
                g.turn.priority_player = Some(B);
                assert!(can(&g, B, b).is_none());
                assert!(
                    g.effect_store
                        .grant_registry
                        .grants_private_library_top_view_of(&g, A, B)
                );
                g.turn.priority_player = Some(A);
                if c.id == 76199 {
                    struct During(bool);
                    impl DecisionMaker for During {
                        fn decide_targets(
                            &mut self,
                            g: &GameState,
                            _: &TargetsContext,
                        ) -> Vec<Target> {
                            assert!(!g.static_library_top_visible_during_announcements(B));
                            self.0 = true;
                            vec![Target::Player(B)]
                        }
                    }
                    fund(&mut g, "r");
                    let mut d = During(false);
                    attempt(&mut g, t, &mut d);
                    assert!(d.0);
                    assert!(g.static_library_top_visible_during_announcements(B));
                    assert_eq!(g.player(B).unwrap().library.last(), Some(&next))
                } else if c.id == 76201 {
                    fund(&mut g, "u");
                    assert!(can(&g, A, t).is_none());
                    g.turn.phase = Phase::FirstMain;
                    g.turn.step = None;
                    assert!(can(&g, A, t).is_some())
                } else if c.id == 76202 {
                    g.turn.phase = Phase::FirstMain;
                    g.turn.step = None;
                    remove(&mut g, s);
                    assert!(can(&g, A, t).is_none());
                    fund(&mut g, "uu");
                    assert!(can(&g, A, t).is_none());
                    vanilla(&mut g);
                    assert!(can(&g, A, t).is_some())
                } else {
                    fund(&mut g, "r");
                    assert!(can(&g, A, t).is_some());
                    cleanup(&mut g);
                    assert!(
                        !g.effect_store
                            .grant_registry
                            .grants_private_library_top_view_of(&g, A, B)
                    )
                }
            }
            76205 => {
                let i = put(&mut g, "Fling", B, L);
                let k = g.object(i).unwrap().stable_id;
                spell(&mut g, c, vec![]);
                let x = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&x));
                if yes {
                    vanilla(&mut g);
                }
                assert_eq!(can(&g, A, x).is_some(), yes);
                if yes {
                    pay(&mut g, x);
                    assert_eq!(g.player(A).unwrap().life, 18);
                    assert!(g.battlefield.is_empty())
                }
            }
            76210 | 76211 | 76213 => {
                let s = enter(&mut g, &c.def);
                assert_eq!(g.current_controller(s), Some(B));
                assert_eq!(g.object(s).unwrap().owner, A);
                queue(&mut g, s, 0);
                if c.id == 76210 {
                    execute(&mut g, A, Effect::create_token_copy(Ch::SpecificObject(s)));
                    let t = *g.battlefield.last().unwrap();
                    assert_ne!(t, s);
                    assert_eq!(g.current_controller(t), Some(B));
                    assert_eq!(g.object(t).unwrap().owner, A)
                } else {
                    let p = if yes { A } else { B };
                    g.turn.priority_player = Some(p);
                    filler(&mut g, p, T::Land, L);
                    g.player_mut(p)
                        .unwrap()
                        .mana_pool
                        .add(ManaSymbol::Colorless, 3);
                    let a = can(&g, p, s).unwrap();
                    act(&mut g, p, a, &mut First).unwrap();
                    resolve(&mut g, true);
                    assert_eq!(g.player(p).unwrap().hand.len(), 1);
                    assert_eq!(g.current_controller(s), Some(B));
                    assert_eq!(
                        life(&g),
                        18,
                        "Xantcha controller should lose life when {p:?} activates"
                    )
                }
            }
            76216 | 76217 => {
                g = table(3);
                let s = place(&mut g, &c.def, A);
                let y = vanilla(&mut g);
                let defend = if yes { B } else { C };
                let other = if yes { C } else { B };
                let q = declare(&mut g, &[(s, At::Player(defend)), (y, At::Player(other))]);
                targets(&mut g, q, s, 1);
                let b = put(&mut g, "Opt", defend, H);
                let o = put(&mut g, "Opt", other, H);
                for p in [defend, other] {
                    g.player_mut(p).unwrap().mana_pool.add(ManaSymbol::Blue, 1);
                }
                g.turn.priority_player = Some(defend);
                assert!(can(&g, defend, b).is_some());
                resolve(&mut g, true);
                g.turn.priority_player = Some(defend);
                assert!(can(&g, defend, b).is_none());
                g.turn.priority_player = Some(other);
                assert!(can(&g, other, o).is_some())
            }
            76248 => {
                let s = place(&mut g, &c.def, A);
                if yes {
                    vanilla(&mut g);
                }
                let t = put(&mut g, "Hopeful Eidolon", A, L);
                let k = g.object(t).unwrap().stable_id;
                let e = entry(&g, s, true, 2, vec![]);
                g.push_to_stack(e);
                pop(&mut g, &mut Pick(t));
                let x = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&x));
                assert!(g.current_has_card_type(x, T::Creature));
                assert!(!g.current_has_subtype(x, Subtype::Aura));
                assert_eq!(g.object(x).unwrap().attached_to, None)
            }
            76252 => {
                let s = place(&mut g, &c.def, A);
                g.set_chosen_creature_type(s, Subtype::Dragon);
                let x = vanilla(&mut g);
                let y = g.create_object_from_definition(&body(1), A, if yes { H } else { G });
                let z = g.create_object_from_definition(&body(1), A, Zone::Stack);
                g.push_to_stack(StackEntry::new(z, A));
                refresh(&mut g);
                assert!(g.current_has_subtype(x, Subtype::Dragon));
                assert!(
                    !g.current_has_subtype(y, Subtype::Dragon)
                        && !g.current_has_subtype(z, Subtype::Dragon)
                )
            }
            76264 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                filler(&mut g, A, T::Land, L);
                let mut q = go(&mut g, &[s]);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(x)).unwrap();
                resolve(&mut g, true);
                if yes {
                    remove(&mut g, s)
                }
                g.move_object_by_effect(x, G).unwrap();
                more(&mut g, &mut First);
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
                assert_eq!(hand(&g), 1);
                let t = token(&g, Subtype::Insect);
                assert!(g.current_has_static_ability_id(t, K::Flying))
            }
            76268 | 76269 => {
                let s = place(&mut g, &c.def, A);
                let x = put(
                    &mut g,
                    if yes {
                        "Triskelion"
                    } else {
                        "Elvish Visionary"
                    },
                    A,
                    G,
                );
                last_ability(&mut g, s, vec![Target::Object(x)]);
                let t = *g.battlefield.last().unwrap();
                assert!(g.current_has_subtype(t, Subtype::Skeleton));
                assert_eq!(g.counter_count(t, P), 0);
                queue(&mut g, t, 0);
                assert!(!g.current_has_static_ability_id(t, K::Flying));
                grant(&mut g, t, S::flying());
                assert!(g.current_has_static_ability_id(t, K::Flying))
            }
            76272 | 76273 => {
                let s = place(&mut g, &c.def, A);
                for _ in 0..if yes { 2 } else { 1 } {
                    filler(&mut g, A, T::Land, L);
                }
                filler(&mut g, B, T::Land, L);
                if c.id == 76273 {
                    g.write_life_total(B, 3);
                }
                let q = hit(&mut g, s);
                assert_eq!(count(&q, s), 1);
                clean(&mut g);
                if c.id == 76273 {
                    assert!(g.player(B).unwrap().has_lost);
                    assert!(!g.player(A).unwrap().has_lost);
                    assert_eq!(hand(&g), 0)
                } else {
                    targets(&mut g, q, s, 1);
                    resolve(&mut g, true);
                    clean(&mut g);
                    assert!(g.player(A).unwrap().has_lost && g.player(B).unwrap().has_lost)
                }
            }
            76300 => {
                let x = vanilla(&mut g);
                let s = enter(&mut g, &c.def);
                queue(&mut g, s, 1);
                if !yes {
                    remove(&mut g, x)
                }
                resolve(&mut g, true);
                assert!(g.battlefield.contains(&s));
                assert_eq!(hand(&g), usize::from(yes))
            }
            76312 => {
                let s = place(&mut g, &c.def, A);
                let x = place(&mut g, &body(5), A);
                let k = g.object(x).unwrap().stable_id;
                g.turn.active_player = B;
                if yes {
                    place(&mut g, &named("Karlov Watchdog", "lock"), B);
                }
                g.set_face_down(x);
                g.move_object_by_effect(x, G).unwrap();
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&y));
                assert_eq!(g.is_face_down(y), yes);
                assert_eq!(power(&g, y), if yes { 2 } else { 5 });
                assert!(ironsmith::targeting::get_ward_costs(&g, y, B).is_empty())
            }
            76313 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                let y = vanilla(&mut g);
                g.set_face_down(x);
                g.set_face_down(y);
                if yes {
                    grant(&mut g, x, S::double_strike())
                }
                go(&mut g, &[x, y]);
                block(&mut g, &[]);
                if yes {
                    let co = g.combat.clone().unwrap();
                    g.turn.step = Some(Step::CombatDamage);
                    let ev = ironsmith::execute_combat_damage_step(&mut g, &co, true);
                    let mut q = TriggerQueue::new();
                    ironsmith::queue_combat_damage_triggers(&mut g, &ev, &mut q);
                    assert_eq!(count(&q, s), 1)
                }
                let q = harm(&mut g);
                assert_eq!(count(&q, s), 1)
            }
            76347 => {
                g = table(3);
                let i = put(&mut g, "Forest", A, L);
                let k = g.object(i).unwrap().stable_id;
                enter(&mut g, &c.def);
                struct Recipient;
                impl DecisionMaker for Recipient {
                    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                        assert!(c.requirements[0].legal_targets.contains(&Target::Player(B)));
                        vec![Target::Player(B)]
                    }
                }
                more(&mut g, &mut Recipient);
                assert_eq!(g.stack[0].targets, [Target::Player(B)]);
                pop(&mut g, &mut Pick(i));
                let x = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_controller(x), Some(B));
                assert!(g.leave_game(if yes { A } else { B }).unwrap());
                assert!(!g.battlefield.contains(&x));
                if !yes {
                    let y = g.find_object_by_stable_id(k).unwrap();
                    assert!(g.exile.contains(&y))
                }
            }
            76369 => {
                let s = enter(&mut g, &c.def);
                if yes {
                    // Destroy through replacement processing, not a raw zone move.
                    execute(&mut g, B, Effect::destroy(ironsmith::ChooseSpec::SpecificObject(s)));
                } else {
                    remove(&mut g, s)
                }
                assert_eq!(g.exile.len(), 1);
                assert!(g.player(A).unwrap().graveyard.is_empty())
            }
            76375 => {
                struct Order;
                impl DecisionMaker for Order {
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
                            .find(|o| o.legal && o.description.to_lowercase().contains("buyback"))
                        {
                            return vec![o.index];
                        }
                        First.decide_options(g, c)
                    }
                }
                let x = put(&mut g, "Whispers of the Muse", A, G);
                let k = g.object(x).unwrap().stable_id;
                filler(&mut g, A, T::Land, L);
                spell(&mut g, c, vec![]);
                fund(&mut g, "5u");
                attempt(&mut g, x, &mut Order);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                let mut h = g.clone();
                pop(&mut g, &mut Many(yes));
                pop(&mut h, &mut Many(!yes));
                let moved = |g: &GameState| {
                    let y = g.find_object_by_stable_id(k).unwrap();
                    assert!(g.exile.contains(&y) || g.player(A).unwrap().hand.contains(&y));
                    g.exile.contains(&y)
                };
                assert_ne!(moved(&g), moved(&h));
            }
            76376 => {
                named_a(&mut g, "Wild Pair", "hand");
                let x = g.create_object_from_definition(&body(2), A, if yes { H } else { G });
                spell(&mut g, c, vec![]);
                fund(&mut g, "1");
                pay(&mut g, x);
                resolve(&mut g, true);
                assert_eq!(drain(&mut g).entries.len(), usize::from(yes))
            }
            76394 => {
                let s = place(&mut g, &c.def, B);
                let x = vanilla(&mut g);
                go(&mut g, &[x]);
                let q = block(&mut g, &[(s, x)]);
                assert_eq!(count(&q, s), 1)
            }
            76413 => {
                let s = enter(&mut g, &c.def);
                queue(&mut g, s, 1);
                assert_eq!(g.stack[0].targets, [Target::Object(s)]);
                let n = power(&g, s);
                resolve(&mut g, true);
                assert_eq!(power(&g, s), n + 2)
            }
            76415 => {
                place(&mut g, &c.def, A);
                let x = put(&mut g, "Llanowar Elves", A, H);
                g.turn.active_player = B;
                ready(&mut g);
                assert!(can(&g, A, x).is_none());
                fund(&mut g, if yes { "g" } else { "u" });
                assert_eq!(can(&g, A, x).is_some(), yes)
            }
            76425 | 76429 => {
                for _ in 0..8 {
                    filler(&mut g, A, T::Land, L);
                }
                let times = if c.id == 76425 { 1 } else { 4 };
                for round in 1..=times {
                    let x = g.create_object_from_definition(&c.def, A, H);
                    let k = g.object(x).unwrap().stable_id;
                    fund(&mut g, "1r");
                    pay(&mut g, x);
                    more(&mut g, &mut First);
                    assert_eq!(g.stack.len(), 2);
                    assert!(g.stack[1].triggering_event.is_some(), "cycling trigger resolves before draw");
                    let old = g.find_object_by_stable_id(k).unwrap();
                    assert!(g.player(A).unwrap().graveyard.contains(&old));
                    let gone = c.id == 76425 && yes;
                    if gone {
                        remove(&mut g, old)
                    }
                    let before = g.library_top_revision(A);
                    resolve(&mut g, true);
                    let y = g.find_object_by_stable_id(k).unwrap();
                    if round == 4 {
                        assert!(g.battlefield.contains(&y))
                    } else {
                        assert_eq!(
                            g.player(A).unwrap().library.contains(&y),
                            !gone,
                            "round {round} result {:?}",
                            g.object(y).unwrap().zone
                        );
                        assert!(g.library_top_revision(A) > before);
                        if gone {
                            assert!(g.exile.contains(&y))
                        }
                    }
                    resolve(&mut g, true);
                    assert!(g.stack.is_empty());
                }
            }
            76441 => {
                let s = place(&mut g, &c.def, A);
                let t = put(
                    &mut g,
                    if yes {
                        "Grizzly Bears"
                    } else {
                        "Raging Goblin"
                    },
                    A,
                    L,
                );
                if yes {
                    g.add_counters(s, CounterType::Verse, 1).unwrap();
                }
                fund(&mut g, "2g");
                pay(&mut g, s);
                assert_eq!(
                    g.counter_count(s, CounterType::Verse),
                    if yes { 2 } else { 1 }
                );
                remove(&mut g, s);
                pop(&mut g, &mut Pick(t));
                assert_eq!(g.battlefield.len(), 1);
                assert_eq!(value(&g, g.battlefield[0]), if yes { 2 } else { 1 })
            }
            76475 | 76477 => {
                struct Yosei(ObjectId, ObjectId);
                impl DecisionMaker for Yosei {
                    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                        c.requirements.iter().flat_map(|r| {
                            [Target::Player(B), Target::Object(self.0), Target::Object(self.1)]
                                .into_iter()
                                .filter(|target| r.legal_targets.contains(target))
                                .take(r.max_targets.unwrap_or(3))
                        }).collect()
                    }
                }
                let s = place(&mut g, &c.def, A);
                let x = fighter(&mut g, B, Subtype::Elf);
                let y = fighter(&mut g, B, Subtype::Goblin);
                g.move_object_by_effect(s, G).unwrap();
                let mut q = drain(&mut g);
                assert_eq!(count(&q, s), 1, "Yosei death trigger");
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Yosei(x, y)).unwrap();
                assert_eq!(
                    g.stack.len(),
                    1,
                    "legal player and permanent targets must permit stacking"
                );
                assert_eq!(g.stack[0].targets.len(), 3);
                if yes {
                    if c.id == 76477 {
                        place(&mut g, &named("Leyline of Sanctity", "hexproof"), B);
                        refresh(&mut g)
                    } else {
                        grant(&mut g, x, S::shroud())
                    }
                }
                resolve(&mut g, true);
                assert!(g.is_tapped(y));
                assert_eq!(g.is_tapped(x), !(yes && c.id == 76475));
                assert_eq!(
                    g.pending_step_skips(B, Step::Untap),
                    u32::from(!(yes && c.id == 76477))
                )
            }
            76479..=76481 => {
                let s = place(&mut g, &c.def, A);
                let a = filler(&mut g, A, T::Artifact, F);
                let y = vanilla(&mut g);
                if c.id == 76480 {
                    let e = entry(
                        &g,
                        s,
                        false,
                        2,
                        vec![Target::Object(if yes { a } else { y })],
                    );
                    g.push_to_stack(e);
                    resolve(&mut g, true);
                    assert_eq!(g.current_has_card_type(a, T::Creature), yes);
                    assert_eq!(power(&g, y), 3);
                    if yes {
                        assert_eq!(power(&g, a), 4)
                    }
                } else {
                    struct Tap(bool, ObjectId);
                    impl DecisionMaker for Tap {
                        fn decide_objects(
                            &mut self,
                            _: &GameState,
                            c: &SelectObjectsContext,
                        ) -> Vec<ObjectId> {
                            if self.0 {
                                c.candidates
                                    .iter()
                                    .filter(|a| a.legal)
                                    .map(|a| a.id)
                                    .collect()
                            } else {
                                vec![]
                            }
                        }
                        fn decide_targets(
                            &mut self,
                            _: &GameState,
                            _: &TargetsContext,
                        ) -> Vec<Target> {
                            vec![Target::Object(self.1)]
                        }
                    }
                    let e = entry(&g, s, false, 1, vec![]);
                    assert!(e.targets.is_empty());
                    g.push_to_stack(e);
                    let mut d = Tap(yes, y);
                    pop(&mut g, &mut d);
                    more(&mut g, &mut d);
                    assert_eq!(g.is_tapped(a), yes);
                    assert_eq!(g.stack.len(), 1);
                    assert_eq!(g.stack[0].targets, [Target::Object(y)]);
                    assert_eq!(g.damage_on(y), 0);
                    resolve(&mut g, true);
                    assert_eq!(g.damage_on(y), u32::from(yes))
                }
            }
            76487 | 76488 => {
                let x = named_a(&mut g, "Isamaru, Hound of Konda", "legend");
                let y = fighter(&mut g, B, Subtype::Elf);
                let spare = vanilla(&mut g);
                go(&mut g, &[x]);
                block(&mut g, &[(y, x)]);
                if yes {
                    remove(&mut g, x)
                }
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let r = reqs(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
                assert!(r[0].legal_targets.contains(&Target::Object(y)));
                assert!(!r[0].legal_targets.contains(&Target::Object(spare)));
                g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(y)]));
                resolve(&mut g, true);
                assert!(!g.battlefield.contains(&y));
            }
            76564 => {
                let x = filler(&mut g, B, T::Artifact, F);
                let s = enter(&mut g, &c.def);
                aimed(&mut g, s, x);
                let mut h = g.clone();
                resolve(&mut h, true);
                assert_eq!(h.current_controller(x), Some(A));
                if yes {
                    remove(&mut g, s)
                } else {
                    change(&mut g, s, Modification::ChangeController(B))
                }
                resolve(&mut g, true);
                assert_eq!(g.current_controller(x), Some(B))
            }
            76573 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                g.add_counters(x, P, 2).unwrap();
                if yes {
                    g.add_counters(x, CounterType::Stun, 3).unwrap();
                }
                g.move_object_by_effect(x, G).unwrap();
                aimed(&mut g, s, s);
                resolve(&mut g, true);
                assert_eq!(g.counter_count(s, P), if yes { 5 } else { 2 })
            }
            76578 | 76580 => {
                let x = vanilla(&mut g);
                let s =
                    g.create_object_from_definition(&c.def, A, if yes { Zone::Command } else { H });
                g.set_as_commander(s, A);
                g.record_commander_cast_from_command_zone(s);
                let key = g.object(s).unwrap().stable_id;
                let w = filler(&mut g, B, T::Planeswalker, F);
                g.add_counters(w, CounterType::Loyalty, 5).unwrap();
                let target = if yes {
                    At::Planeswalker(w)
                } else {
                    At::Player(B)
                };
                declare(&mut g, &[(x, target.clone())]);
                block(&mut g, &[]);
                fund(&mut g, "ub");
                let a = can(&g, A, s).unwrap();
                assert!(matches!(a, LegalAction::ActivateAbility { .. }));
                act(&mut g, A, a, &mut First).unwrap();
                assert!(g.stack.last().unwrap().is_ability);
                resolve(&mut g, true);
                let y = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(g.commander_cast_count(y), 1);
                assert!(g.is_tapped(y));
                assert_eq!(
                    ironsmith::combat_state::get_attack_target(g.combat.as_ref().unwrap(), y),
                    Some(&target)
                )
            }
            75695 => {
                let x = named_a(&mut g, "Grizzly Bears", "named");
                if yes {
                    spell(&mut g, c, vec![Target::Object(x)]);
                }
                assert_eq!(
                    g.current_name(x).unwrap(),
                    if yes {
                        "Legitimate Businessperson"
                    } else {
                        "Grizzly Bears"
                    }
                );
                struct Name(&'static str, bool);
                impl DecisionMaker for Name {
                    fn decide_text(
                        &mut self,
                        _: &GameState,
                        _: &ironsmith::decisions::context::TextInputContext,
                    ) -> String {
                        self.1 = true;
                        self.0.into()
                    }
                }
                let mut dm = Name(
                    if yes {
                        "Legitimate Businessperson"
                    } else {
                        "Grizzly Bears"
                    },
                    false,
                );
                let e = Effect::choose_card_name(ironsmith::PlayerFilter::You, None, "named");
                let result = ironsmith::effects::execute_effect(
                    &mut g,
                    &e,
                    &mut ironsmith::EffectContext::new(x, A, &mut dm),
                );
                assert!(dm.1);
                if yes {
                    assert!(
                        result.is_err(),
                        "accepted a name that exists only through Witness Protection"
                    );
                } else {
                    result.unwrap();
                    assert_eq!(g.chosen_named_option(x), Some("Grizzly Bears"));
                }
            }
            76255 | 76256 => {
                use ironsmith::{
                    EffectContext, PlanarCardKind, PlayerFilter, effects::execute_effect,
                    events::other::DieRolledEvent,
                };
                let s = enter(&mut g, &c.def);
                assert_eq!(g.counter_count(s, P), 2);
                if c.id == 76256 {
                    g.force_next_die_roll(if yes { 1 } else { 6 });
                    let mut d = Many(yes);
                    let event = execute_effect(
                        &mut g,
                        &Effect::roll_die(6, PlayerFilter::You),
                        &mut EffectContext::new(s, A, &mut d),
                    )
                    .unwrap();
                    let roll = event
                        .events
                        .iter()
                        .find_map(|e| e.downcast::<DieRolledEvent>())
                        .unwrap();
                    assert_eq!(roll.result, if yes { 0 } else { 7 });
                    assert_eq!(g.counter_count(s, P), 1);
                } else {
                    let deck = |n: &str| {
                        (0..10)
                            .map(|i| {
                                (
                                    CardDefinitionBuilder::new(
                                        CardId::new(),
                                        format!("{n} Plane {i}"),
                                    )
                                    .card_types(vec![T::Sorcery])
                                    .build(),
                                    PlanarCardKind::Plane,
                                )
                            })
                            .collect::<Vec<_>>()
                    };
                    g.enable_planechase(vec![(A, deck("A")), (B, deck("B"))])
                        .unwrap();
                    g.reveal_starting_plane().unwrap();
                    g.force_next_die_roll(6);
                    if yes {
                        // The same chooser successfully pays for Xenosquirrels in the d6 control.
                        g.roll_planar_die_with_decision_maker(A, false, &mut Many(true))
                            .unwrap();
                    } else {
                        g.roll_planar_die_with_decision_maker(A, false, &mut Decide(false))
                            .unwrap();
                    }
                    let events = g.take_pending_trigger_events();
                    let roll = events
                        .iter()
                        .find_map(|e| e.downcast::<DieRolledEvent>())
                        .unwrap();
                    assert!(roll.is_planar);
                    assert_eq!(roll.natural_result, roll.result);
                    assert_eq!(g.counter_count(s, P), if yes { 1 } else { 2 })
                }
            }
            _ => unreachable!(),
        }
    }
}
