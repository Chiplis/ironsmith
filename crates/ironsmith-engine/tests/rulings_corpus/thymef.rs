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
use ironsmith::ChooseSpec as Ch;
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
fn clean(g: &mut GameState) {
    ironsmith::apply_state_based_actions(g).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap()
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
fn begin(g: &mut GameState) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn alt(g: &GameState, x: ObjectId) -> LegalAction {
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:ironsmith::CastingMethod::Alternative(_),..}if *spell_id==x)).unwrap()
}
struct Number(u32);
impl DecisionMaker for Number {
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        self.0.clamp(c.min, c.max)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.starts_with("Reveal using Miracle"))
        {
            return vec![o.index];
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.to_lowercase().contains("squad"))
        {
            // Repeatable optional costs take one selected index per payment.
            return vec![o.index; self.0 as usize];
        }
        First.decide_options(g, c)
    }
}
fn delayed(g: &mut GameState, s: ObjectId) {
    more(g, &mut First);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[1].object_id, s);
    resolve(g, true)
}
fn free(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
}
pub(super) fn run(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        for face in &c.faces {
            g.register_linked_face_definition(face);
        }
        match c.id {
            75194 => {
                use ironsmith::grant_registry::{GrantSource, PlayFromConstraints};
                let s = place(&mut g, &c.def, A);
                let defs = subject(
                    &json!({"route":"valki-god-of-lies-tibalt-cosmic-impostor","faces":["Valki, God of Lies","Tibalt, Cosmic Impostor"]}),
                );
                for f in &defs {
                    g.register_linked_face_definition(f);
                }
                g.create_object_from_definition(&defs[0], A, L);
                let x = put(
                    &mut g,
                    if yes { "Divination" } else { "Treasure Cruise" },
                    A,
                    X,
                );
                g.effect_store.grant_registry.grant_play_from_to_card(
                    x,
                    X,
                    A,
                    PlayFromConstraints::default(),
                    GrantSource::Effect {
                        source_id: s,
                        expires_end_of_turn: 2,
                    },
                );
                fund(&mut g, "7u");
                pay(&mut g, x);
                more(&mut g, &mut First);
                assert_eq!(g.stack.len(), 2);
                struct Tibalt(bool);
                impl DecisionMaker for Tibalt {
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if let Some(o) = c
                            .options
                            .iter()
                            .find(|o| o.legal && o.description.contains("Tibalt"))
                        {
                            self.0 = true;
                            return vec![o.index];
                        }
                        First.decide_options(g, c)
                    }
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                }
                let mut d = Tibalt(false);
                pop(&mut g, &mut d);
                assert_eq!(g.stack.len(), 2);
                let result = g.stack[1].object_id;
                let cascade_mv = value(&g, g.stack[0].object_id);
                assert_eq!(cascade_mv, if yes { 3 } else { 8 });
                assert!(!g.stack[1].is_ability);
                assert!(
                    value(&g, result) < cascade_mv,
                    "cascade {cascade_mv} admitted {:?} with mana value {}",
                    g.current_name(result),
                    value(&g, result)
                );
                if yes {
                    assert!(!d.0);
                    assert_eq!(value(&g, result), 2)
                } else {
                    assert!(d.0 || value(&g, result) == 7)
                }
            }
            75298 => {
                let will = place(&mut g, &c.def, A);
                let rowan = named_a(&mut g, "Rowan Kenrith", "partner");
                let x = fighter(&mut g, B, Subtype::Elf);
                let e = entry(&g, will, true, 0, vec![Target::Object(x)]);
                g.push_to_stack(e);
                resolve(&mut g, true);
                let e = entry(&g, rowan, true, 0, vec![Target::Player(B)]);
                g.push_to_stack(e);
                resolve(&mut g, true);
                g.turn.turn_number += 1;
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
                if yes {
                    g.tap(x)
                } else {
                    named_a(&mut g, "Ghostly Prison", "attack tax");
                }
                // Both planeswalkers are otherwise legal untaxed defenders. Their
                // resolved effects continue after the objects leave.
                g.move_object_by_effect(will, G).unwrap();
                g.move_object_by_effect(rowan, G).unwrap();
                let fresh = g.create_object_from_definition(&body(2), B, F);
                // Direct battlefield fixtures bypass the normal entry path.
                g.set_summoning_sick(fresh);
                ready(&mut g);
                assert!(!ironsmith::can_attack(g.object(fresh).unwrap(), &g));
                if yes {
                    assert!(!ironsmith::can_attack(g.object(x).unwrap(), &g));
                }
                declare(&mut g, &[]);
                assert!(g.combat.as_ref().unwrap().attackers.is_empty());
            }
            75312 => {
                let x =
                    g.create_object_from_definition(&c.def, A, if yes { Zone::Command } else { H });
                if yes {
                    g.set_as_commander(x, A);
                    g.record_commander_cast_from_command_zone(x);
                }
                let command_cast = |g: &GameState| {
                    ironsmith::decision::compute_commander_actions(g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
                };
                fund(&mut g, "4uu");
                assert_eq!(free(&g, x).is_some(), !yes);
                assert!(!command_cast(&g));
                if yes {
                    fund(&mut g, "2");
                    assert!(command_cast(&g))
                } else {
                    assert!(!g.player(A).unwrap().is_commander(x))
                }
            }
            75425 => {
                let x = place(&mut g, &named("Isamaru, Hound of Konda", "commander"), B);
                let k = g.object(x).unwrap().stable_id;
                if yes {
                    g.set_as_commander(x, B);
                }
                let f = put(&mut g, "Forest", B, L);
                let key = g.object(f).unwrap().stable_id;
                let i = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(i, A).with_targets(vec![Target::Object(x)]));
                pop(&mut g, &mut Pick(f));
                ironsmith::rules::state_based::apply_state_based_actions_with(
                    &mut g,
                    &mut Decide(true),
                )
                .unwrap();
                let y = g.find_object_by_stable_id(key).unwrap();
                assert!(g.battlefield.contains(&y) && g.is_tapped(y));
                let z = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(
                    g.object(z).unwrap().zone,
                    if yes { Zone::Command } else { X }
                );
            }
            76341 => {
                let i = g.create_object_from_definition(&c.faces[1], A, Zone::Stack);
                g.push_to_stack(StackEntry::new(i, A));
                resolve(&mut g, true);
                let offer = |g: &GameState| {
                    ironsmith::compute_legal_actions(g, A)
                        .unwrap()
                        .into_iter()
                        .find(|a| matches!(a, LegalAction::ActivateManaAbility { .. }))
                };
                g.write_life_total(A, 1);
                let a = offer(&g).unwrap();
                if yes {
                    act(&mut g, A, a, &mut First).unwrap();
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 1)
                } else {
                    g.write_life_total(A, 0);
                }
                assert_eq!(g.player(A).unwrap().life, 0);
                assert!(offer(&g).is_none());
            }
            76585 => {
                let s = place(&mut g, &c.def, A);
                for _ in 0..5 {
                    filler(&mut g, A, T::Land, L);
                    g.force_next_coin_flip(ironsmith_core::CoinFace::Heads);
                }
                let q = go(&mut g, &[s]);
                targets(&mut g, q, s, 1);
                pop(&mut g, &mut Number(5));
                assert_eq!(hand(&g), 5);
                let f = put(&mut g, "Fling", A, H);
                if !yes {
                    remove(&mut g, s)
                }
                assert_eq!(free(&g, f).is_some(), yes);
                if yes {
                    pay(&mut g, f);
                    assert!(!g.battlefield.contains(&s))
                }
            }
            76589 => {
                let s = place(&mut g, &c.def, A);
                let b = place(&mut g, &body(if yes { 3 } else { 5 }), B);
                go(&mut g, &[s]);
                block(&mut g, &[(b, s)]);
                fund(&mut g, "2r");
                attempt(&mut g, s, &mut Pick(b));
                resolve(&mut g, true);
                assert_eq!(g.damage_on(b), 3);
                clean(&mut g);
                assert_eq!(g.battlefield.contains(&b), !yes);
                harm(&mut g);
                assert_eq!(life(&g), if yes { 11 } else { 13 });
            }
            76611 => {
                let s = place(&mut g, &c.def, A);
                filler(&mut g, A, T::Land, L);
                fund(&mut g, "8uuuu");
                cast(
                    &mut g,
                    A,
                    &named(
                        if yes {
                            "Enter the Infinite"
                        } else {
                            "Brilliant Plan"
                        },
                        "large",
                    ),
                );
                delayed(&mut g, s);
                let t = token(&g, Subtype::Elemental);
                assert_eq!(value(&g, g.stack[0].object_id), if yes { 12 } else { 5 });
                assert_eq!(power(&g, t), 4);
                assert_eq!(life(&g), if yes { 10 } else { 20 })
            }
            76622 => {
                for n in [
                    "Lost Mine of Phandelver",
                    "Tomb of Annihilation",
                    "Dungeon of the Mad Mage",
                    "Undercity",
                ] {
                    ironsmith::dungeon::register_dungeon_definition(&named(n, "dungeon")).unwrap();
                }
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                g.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![Effect::deal_damage(
                        if yes { 12 } else { 1 },
                        Ch::SpecificObject(s),
                    )],
                ));
                resolve(&mut g, true);
                let q = drain(&mut g);
                clean(&mut g);
                assert_eq!(g.battlefield.contains(&s), !yes);
                targets(&mut g, q, s, 1);
                resolve(&mut g, true);
                assert!(g.active_dungeon(A).is_some())
            }
            76629 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                let e = entry(&g, s, true, 0, vec![]);
                g.push_to_stack(e);
                resolve(&mut g, true);
                if yes {
                    let e = entry(&g, s, true, 0, vec![]);
                    g.push_to_stack(e);
                    resolve(&mut g, true);
                }
                let y = enter(&mut g, &body(2));
                assert_eq!(g.counter_count(x, P), 0);
                assert_eq!(g.counter_count(s, P), 0);
                assert_eq!(g.counter_count(y, P), 1 + u32::from(yes))
            }
            76652 => {
                g = table(3);
                let s = place(&mut g, &c.def, A);
                let t = g.create_object_from_definition(&body(2), B, H);
                let k = g.object(t).unwrap().stable_id;
                let q = go(&mut g, &[s]);
                targets(&mut g, q, s, 1);
                pop(&mut g, &mut Pick(t));
                let x = g.find_object_by_stable_id(k).unwrap();
                assert!(g.battlefield.contains(&x) && g.is_tapped(x));
                assert_eq!(g.current_controller(x), Some(A));
                assert!(g.leave_game(if yes { A } else { B }).unwrap());
                assert!(!g.battlefield.contains(&x));
                if yes {
                    assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()))
                }
            }
            76664 | 76665 => {
                let s = place(&mut g, &c.def, A);
                last_ability(&mut g, s, vec![]);
                let x = vanilla(&mut g);
                let y = vanilla(&mut g);
                begin(&mut g);
                go(&mut g, &[x]);
                g.turn.step = Some(Step::EndCombat);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                let aim = if yes { x } else { y };
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(aim)).unwrap();
                assert_eq!(g.stack[0].targets, [Target::Object(aim)]);
                resolve(&mut g, true);
                assert!(!g.is_tapped(aim));
                let mut r = TurnRunner::from_state_for_sync(State::EndCombatPriority);
                r.advance(&mut g, &mut q).unwrap();
                assert_eq!(r.state().sync_name(), State::BeginCombat.sync_name())
            }
            76667 | 76668 | 76670 | 76671 => {
                let s = place(&mut g, &c.def, A);
                let n = if c.id == 76667 {
                    0
                } else if yes {
                    3
                } else {
                    2
                };
                if c.id == 76667 && yes {
                    named_a(&mut g, "Glorious Anthem", "buff");
                }
                if c.id == 76668 && yes {
                    named_a(&mut g, "Parallel Lives", "double");
                }
                let observer =
                    (c.id == 76670).then(|| named_a(&mut g, "Mentor of the Meek", "observe"));
                let x = put(&mut g, "Stonecoil Serpent", A, H);
                fund(&mut g, "4");
                attempt(&mut g, x, &mut Number(n));
                delayed(&mut g, s);
                let hydras = g
                    .battlefield
                    .iter()
                    .copied()
                    .filter(|&i| {
                        g.object(i).unwrap().kind == ironsmith::ObjectKind::Token
                            && g.current_has_subtype(i, Subtype::Hydra)
                    })
                    .collect::<Vec<_>>();
                assert_eq!(hydras.len(), if c.id == 76668 && yes { 2 } else { 1 });
                for &i in &hydras {
                    assert_eq!(g.counter_count(i, P), n)
                }
                if let Some(o) = observer {
                    assert_eq!(count(&drain(&mut g), o), 1)
                }
                if c.id == 76667 {
                    clean(&mut g);
                    assert_eq!(g.battlefield.contains(&hydras[0]), yes)
                }
            }
            76672 => {
                let s = place(&mut g, &c.def, A);
                let y = vanilla(&mut g);
                if yes {
                    let a = named_a(&mut g, "Cho-Manno, Revolutionary", "prevent");
                    let _ = a;
                }
                let target = if yes {
                    *g.battlefield.last().unwrap()
                } else {
                    y
                };
                go(&mut g, &[s]);
                let mut q = block(&mut g, &[]);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(target)).unwrap();
                resolve(&mut g, true);
                assert_eq!(g.damage_on(target), u32::from(!yes));
                harm(&mut g);
                assert_eq!(
                    life(&g),
                    20,
                    "combat prevention missing when ping prevention was {yes}"
                )
            }
            76726 => {
                let x = vanilla(&mut g);
                let y = yes.then(|| fighter(&mut g, B, Subtype::Elf));
                let s = enter(&mut g, &c.def);
                let before = power(&g, s);
                queue(&mut g, s, 1);
                pop(&mut g, &mut Many(false));
                assert_eq!(power(&g, x), 1);
                assert_eq!(power(&g, s), before);
                if let Some(y) = y {
                    assert_eq!(power(&g, y), 3)
                }
            }
            76739 | 76744 => {
                let x = g.create_object_from_definition(&c.def, A, L);
                let k = g.object(x).unwrap().stable_id;
                let n = if yes { 2 } else { 1 };
                fund(&mut g, if yes { "5w" } else { "3w" });
                let i = g.new_object_id();
                g.push_to_stack(StackEntry::ability(i, A, vec![Effect::draw(1)]));
                let mut d = Number(n);
                pop(&mut g, &mut d);
                more(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1, "miracle must trigger after reveal");
                pop(&mut g, &mut d);
                assert_eq!(g.stack.len(), 1, "miracle must cast Zephyrim");
                assert!(!g.stack[0].is_ability);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                pop(&mut g, &mut d);
                let s = g.find_object_by_stable_id(k).unwrap();
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.len(), 1 + n as usize);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&t| g.object(t).unwrap().kind == ironsmith::ObjectKind::Token)
                        .count(),
                    n as usize
                );
            }
            76761 => {
                struct Pitch(ObjectId);
                impl DecisionMaker for Pitch {
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        if c.candidates.iter().any(|v| v.legal && v.id == self.0) {
                            vec![self.0]
                        } else {
                            First.decide_objects(g, c)
                        }
                    }
                    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                        let ts = &c.requirements[0].legal_targets;
                        vec![if ts.contains(&Target::Player(B)) {
                            Target::Player(B)
                        } else {
                            Target::Player(C)
                        }]
                    }
                }
                g = table(3);
                let s = place(&mut g, &c.def, A);
                let t = place(&mut g, &body(if yes { 3 } else { 5 }), A);
                fund(&mut g, "3r");
                pay(&mut g, s);
                resolve(&mut g, true);
                let x = put(&mut g, "Fling", A, H);
                let mut dm = Pitch(t);
                attempt(&mut g, x, &mut dm);
                more(&mut g, &mut dm);
                assert!(!g.battlefield.contains(&t));
                assert_eq!(g.stack.len(), 2);
                pop(&mut g, &mut dm);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, true);
                resolve(&mut g, true);
                let n = if yes { 37 } else { 35 };
                assert_eq!((life(&g), g.player(C).unwrap().life), (n, n));
                assert!(g.battlefield.contains(&s))
            }
            76800 => {
                let s = place(&mut g, &c.def, A);
                let x = put(&mut g, "Forest", A, L);
                let k = g.object(x).unwrap().stable_id;
                let q = hit(&mut g, s);
                targets(&mut g, q, s, 1);
                if yes {
                    pop(&mut g, &mut Pick(x))
                } else {
                    resolve(&mut g, false)
                }
                let t = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.battlefield.contains(&t), yes);
                assert_eq!(hand(&g), usize::from(!yes));
            }
            76802 => {
                let s = place(&mut g, &c.def, A);
                if yes {
                    vanilla(&mut g);
                }
                let i = put(&mut g, "Insurrection", B, Zone::Stack);
                g.push_to_stack(StackEntry::new(i, B));
                resolve(&mut g, true);
                assert_eq!(g.current_controller(s), Some(B));
                queue(&mut g, s, 1 + usize::from(yes));
                while !g.stack.is_empty() {
                    resolve(&mut g, true)
                }
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| g.current_has_subtype(x, Subtype::Treasure)
                            && g.current_controller(x) == Some(A))
                        .count(),
                    1 + usize::from(yes)
                )
            }
            76814 => {
                if yes {
                    let x = put(&mut g, "Stonecoil Serpent", A, H);
                    attempt(&mut g, x, &mut Number(0));
                    resolve(&mut g, true);
                    clean(&mut g)
                }
                let s = place(&mut g, &c.def, A);
                g.add_counters(s, P, 2).unwrap();
                let x = put(&mut g, "Stonecoil Serpent", A, H);
                fund(&mut g, "4");
                attempt(&mut g, x, &mut Number(3));
                more(&mut g, &mut First);
                assert_eq!(g.stack.len(), if yes { 1 } else { 2 });
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if yes { 1 } else { 3 }
                );
                if !yes {
                    resolve(&mut g, true);
                    assert_eq!(g.counter_count(s, P), 4)
                }
            }
            76859 => {
                let mut ds = vec![
                    named("Forest", "land"),
                    named("Island", "land"),
                    named("Opt", "instant"),
                    named("Llanowar Elves", "mana"),
                ];
                if !yes {
                    ds.push(body(2))
                }
                assert_eq!(g.validate_companion_definition(&c.def, &ds, 1).is_ok(), yes)
            }
            76924 => {
                let x = fighter(&mut g, A, Subtype::Human);
                let y = fighter(&mut g, B, Subtype::Human);
                let z = fighter(&mut g, if yes { A } else { B }, Subtype::Elf);
                spell(&mut g, c, vec![]);
                assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
                assert!(g.battlefield.contains(&z))
            }
            76948 => {
                named_a(&mut g, "Mirror Gallery", "legends");
                place(&mut g, &c.def, A);
                if yes {
                    place(&mut g, &c.def, A);
                }
                let x = place(&mut g, &body(2), A);
                let mut q = begin(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.len(), 1 + usize::from(yes));
                resolve(&mut g, true);
                assert_eq!(power(&g, x), 4);
                if yes {
                    resolve(&mut g, true);
                    assert_eq!(power(&g, x), 8)
                }
            }
            76956 => {
                place(&mut g, &c.def, A);
                let x = filler(&mut g, A, T::Artifact, F);
                g.move_object_by_effect(x, G).unwrap();
                if yes {
                    filler(&mut g, B, T::Land, H);
                }
                let mut q = TriggerQueue::new();
                TurnRunner::from_state_for_sync(State::EndStep)
                    .advance(&mut g, &mut q)
                    .unwrap();
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.len(), 1);
                pop(&mut g, &mut Many(false));
                assert_eq!(life(&g), if yes { 20 } else { 17 });
                assert!(g.player(B).unwrap().hand.is_empty());
            }
            76963 => {
                let x = place(&mut g, &named("Hydroid Krasis", "variable"), B);
                g.add_counters(x, P, 6).unwrap();
                let t = put(&mut g, "Divination", B, L);
                let k = g.object(t).unwrap().stable_id;
                g.set_random_seed(if yes { 714 } else { 431 });
                assert_eq!(value(&g, x), 2);
                spell(&mut g, c, vec![Target::Object(x)]);
                assert!(
                    g.player(B)
                        .unwrap()
                        .library
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
                assert_eq!(g.player(B).unwrap().library.len(), 1)
            }
            76974 => {
                let s = place(&mut g, &c.def, A);
                let p = if yes {
                    change(&mut g, s, Modification::ChangeController(B));
                    B
                } else {
                    A
                };
                g.turn.active_player = p;
                g.turn.priority_player = Some(p);
                g.mark_main_phase_started();
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                assert_eq!(count(&q, s), 1);
                struct Choice(PlayerId, bool);
                impl DecisionMaker for Choice {
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        assert_eq!(c.player, self.0);
                        if c.options.len() >= 4 {
                            self.1 = true;
                            vec![1]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                }
                let mut dm = Choice(p, false);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                assert_eq!(g.stack[0].controller, p);
                pop(&mut g, &mut dm);
                assert!(dm.1);
                assert_eq!(g.player(p).unwrap().life, 18);
                assert_eq!(g.counter_count(s, P), 1)
            }
            76993 => {
                let s = place(&mut g, &c.def, A);
                let x = put(&mut g, "Walking Corpse", A, G);
                last_ability(&mut g, s, vec![Target::Object(x)]);
                assert!(can(&g, A, x).is_none());
                fund(&mut g, "1b");
                if yes {
                    ready(&mut g)
                }
                assert_eq!(can(&g, A, x).is_some(), !yes)
            }
            77002 => {
                let s = place(&mut g, &c.def, A);
                let y = fighter(&mut g, B, Subtype::Elf);
                grant(&mut g, y, S::hexproof());
                let a = put(&mut g, if yes { "Pacifism" } else { "Utopia Sprawl" }, A, L);
                let key = g.object(a).unwrap().stable_id;
                let q = go(&mut g, &[s]);
                targets(&mut g, q, s, 1);
                assert!(g.stack[0].targets.is_empty());
                struct Aura(ObjectId, ObjectId);
                impl DecisionMaker for Aura {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        for x in [self.0, self.1] {
                            if c.candidates.iter().any(|v| v.legal && v.id == x) {
                                return vec![x];
                            }
                        }
                        First.decide_objects(g, c)
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if let Some(o) = c
                            .options
                            .iter()
                            .find(|v| v.legal && v.object_id == Some(self.1))
                        {
                            vec![o.index]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                }
                pop(&mut g, &mut Aura(a, y));
                let t = g.find_object_by_stable_id(key).unwrap();
                if yes {
                    assert_eq!(
                        g.object(t).unwrap().attached_to,
                        Some(AttachmentTarget::Object(y))
                    )
                } else {
                    assert!(g.player(A).unwrap().library.contains(&t))
                }
            }
            77006 => {
                struct Dredge(bool, bool);
                impl DecisionMaker for Dredge {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        if c.player == B {
                            self.1 = true;
                            false
                        } else {
                            c.can_accept
                        }
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if c.player == B {
                            self.1 = true;
                        }
                        // Replacement menus label effects by source card.
                        let want = if self.0 && !self.1 {
                            "weirding"
                        } else {
                            "stinkweed imp"
                        };
                        if let Some(o) = c
                            .options
                            .iter()
                            .find(|v| v.legal && v.description.to_lowercase().contains(want))
                        {
                            vec![o.index]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                }
                let s = place(&mut g, &c.def, A);
                let x = put(&mut g, "Stinkweed Imp", A, G);
                let k = g.object(x).unwrap().stable_id;
                for _ in 0..7 {
                    filler(&mut g, A, T::Land, L);
                }
                g.push_to_stack(StackEntry::ability(s, A, vec![Effect::draw(1)]));
                let mut d = Dredge(yes, false);
                pop(&mut g, &mut d);
                assert!(
                    g.player(A)
                        .unwrap()
                        .hand
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
                assert_eq!(g.player(A).unwrap().library.len(), 2);
                assert_eq!(d.1, yes)
            }
            77008 => {
                let s = place(&mut g, &c.def, A);
                let x = named_a(&mut g, "Glorious Anthem", "enchantment");
                last_ability(&mut g, s, vec![Target::Object(x)]);
                if yes {
                    remove(&mut g, s)
                }
                cleanup(&mut g);
                assert!(g.current_has_card_type(x, T::Creature));
                assert_eq!(power(&g, x), 4);
                let y = g.move_object_by_effect(x, H).unwrap();
                let z = g.move_object_by_effect(y, F).unwrap();
                refresh(&mut g);
                assert!(!g.current_has_card_type(z, T::Creature))
            }
            77010 => {
                let x = g.create_object_from_definition(&c.def, A, H);
                fund(&mut g, "1r");
                let a = alt(&g, x);
                act(&mut g, A, a, &mut First).unwrap();
                resolve(&mut g, true);
                let s = *g.battlefield.last().unwrap();
                named_a(&mut g, "Mirror Gallery", "legend");
                execute(&mut g, A, Effect::create_token_copy(Ch::SpecificObject(s)));
                let t = *g.battlefield.last().unwrap();
                assert_ne!(s, t);
                assert!(g.current_has_static_ability_id(s, K::Haste));
                assert!(!g.current_has_static_ability_id(t, K::Haste));
                end(&mut g);
                assert!(g.battlefield.contains(&t));
                assert!(!g.battlefield.contains(&s));
                assert_eq!(hand(&g), 1)
            }
            77020 => {
                let s = place(&mut g, &c.def, A);
                let n = if yes { 3 } else { 1 };
                for _ in 0..n {
                    g.create_token_object_from_definition(&body(2), A, F);
                }
                execute(
                    &mut g,
                    A,
                    Effect::destroy_all(ironsmith::ObjectFilter::creature()),
                );
                assert!(!g.battlefield.contains(&s));
                queue(&mut g, s, n);
                while !g.stack.is_empty() {
                    resolve(&mut g, true)
                }
                assert_eq!(life(&g), 20 - n as i32)
            }
            77024 => {
                let s = place(&mut g, &c.def, A);
                grant(&mut g, s, S::shroud());
                for _ in 0..3 {
                    filler(&mut g, A, T::Land, L);
                }
                let q = hit(&mut g, s);
                targets(&mut g, q, s, 1);
                assert!(g.stack[0].targets.is_empty());
                if yes {
                    pop(&mut g, &mut Pick(s))
                } else {
                    resolve(&mut g, false)
                }
                assert_eq!(g.battlefield.contains(&s), !yes);
                assert_eq!(hand(&g), if yes { 2 } else { 1 })
            }
            77027 => {
                let s = place(&mut g, &c.def, A);
                filler(&mut g, B, T::Land, L);
                execute(&mut g, B, Effect::draw(1));
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                let t = *g.battlefield.last().unwrap();
                assert_ne!(s, t);
                g.write_life_total(A, if yes { 1 } else { 3 });
                let i = put(&mut g, "Earthquake", B, Zone::Stack);
                g.object_mut(i).unwrap().x_value = Some(1);
                g.push_to_stack(StackEntry::new(i, B).with_x(1));
                resolve(&mut g, true);
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::check_and_apply_sbas_with(&mut g, &mut q, &mut First)
                    .unwrap();
                ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.player(A).unwrap().has_lost, yes);
                assert_eq!(g.stack.len(), usize::from(!yes))
            }
            77034 => {
                let s = place(&mut g, &c.def, A);
                let sticker = g.add_accessible_name_sticker(
                    A,
                    if yes { "__ ! 'Alpha" } else { "__ ! 'Bravo" },
                );
                g.apply_available_name_sticker(A, s, sticker, 0).unwrap();
                assert_eq!(g.name_sticker_count_starting_with(s, 'A'), u32::from(yes));
                change(&mut g, s, Modification::AddCardTypes(vec![T::Creature]));
                let n = power(&g, s);
                let q = go(&mut g, &[s]);
                targets(&mut g, q, s, 1);
                struct Letter;
                impl DecisionMaker for Letter {
                    fn decide_text(
                        &mut self,
                        _: &GameState,
                        _: &ironsmith::decisions::context::TextInputContext,
                    ) -> String {
                        "A".into()
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if let Some(o) = c.options.iter().find(|o| o.legal && o.description == "A")
                        {
                            vec![o.index]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                }
                pop(&mut g, &mut Letter);
                assert_eq!(power(&g, s), n + i32::from(yes))
            }
            80818 => {
                let s = place(&mut g, &c.def, A);
                let x = named_a(&mut g, "Isamaru, Hound of Konda", "legend");
                let ids = if yes { vec![s, x] } else { vec![s] };
                go(&mut g, &ids);
                execute(
                    &mut g,
                    A,
                    Effect::destroy_all(ironsmith::ObjectFilter::creature()),
                );
                queue(&mut g, s, usize::from(yes));
                if yes {
                    resolve(&mut g, true);
                    assert_eq!(g.turn_store.additional_phases.len(), 1)
                }
            }
            80820 => {
                let s = enter(&mut g, &c.def);
                let n = power(&g, s);
                let x = place(&mut g, &body(n + 1), B);
                change(
                    &mut g,
                    x,
                    Modification::SetColors(if yes {
                        ironsmith::ColorSet::RED
                    } else {
                        ironsmith::ColorSet::BLUE
                    }),
                );
                let k = g.object(x).unwrap().stable_id;
                let before = if yes {
                    ironsmith::ColorSet::RED
                } else {
                    ironsmith::ColorSet::BLUE
                };
                assert_eq!(g.current_colors(x), Some(before));
                aimed(&mut g, s, x);
                resolve(&mut g, true);
                let ex = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&ex));
                assert_ne!(g.current_colors(ex), Some(before));
                let r = named_a(&mut g, "Raging Goblin", "red");
                ping(&mut g, r, s);
                assert_eq!(g.damage_on(s), u32::from(!yes))
            }
            80823 => {
                let s = place(&mut g, &c.def, A);
                for _ in 0..5 {
                    fighter(&mut g, A, Subtype::Human);
                }
                g.turn.turn_number += 1;
                if yes {
                    enter(&mut g, &named("Elite Vanguard", "human"));
                }
                filler(&mut g, A, T::Land, L);
                let q = begin(&mut g);
                targets(&mut g, q, s, usize::from(yes));
                if yes {
                    resolve(&mut g, true)
                }
                assert_eq!(hand(&g), usize::from(yes));
            }
            _ => unreachable!(),
        }
    }
}
