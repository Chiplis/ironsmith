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
fn ping(g: &mut GameState, s: ObjectId, x: ObjectId) {
    g.push_to_stack(StackEntry::ability(
        s,
        A,
        vec![Effect::deal_damage(1, Ch::SpecificObject(x))],
    ));
    resolve(g, true)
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
fn unitless() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Zero")
        .card_types(vec![T::Creature])
        .power_toughness(PowerToughness::fixed(1, 1))
        .build()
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
fn kick(g: &mut GameState, c: &Case, yes: bool) -> ObjectId {
    let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
    if yes {
        paid.pay_times(0, 1);
    }
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let k = g.object(id).unwrap().stable_id;
    g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
    g.push_to_stack(StackEntry::new(id, A).with_optional_costs_paid(paid));
    resolve(g, true);
    g.find_object_by_stable_id(k).unwrap()
}
fn clean(g: &mut GameState) {
    ironsmith::apply_state_based_actions(g).unwrap();
    g.refresh_continuous_state().unwrap();
}
pub(super) fn run(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        for f in &c.faces {
            g.register_linked_face_definition(f);
        }
        match c.id {
            74349 => {
                let s = kick(&mut g, c, yes);
                queue(&mut g, s, usize::from(yes));
                if yes {
                    resolve(&mut g, true)
                }
                assert_eq!(g.battlefield.len(), 1 + usize::from(yes));
                let x = vanilla(&mut g);
                let q = go(&mut g, &[x]);
                assert_eq!(count(&q, s), 1);
                if yes {
                    let t = *g
                        .battlefield
                        .iter()
                        .find(|&&id| id != s && id != x)
                        .unwrap();
                    assert_eq!(power(&g, t), 1);
                    assert_eq!(count(&q, t), 1)
                }
            }
            74365 => {
                place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                let y = vanilla(&mut g);
                filler(&mut g, A, T::Land, L);
                go(&mut g, &[x]);
                g.add_counters(if yes { x } else { y }, P, 1).unwrap();
                end(&mut g);
                assert_eq!(hand(&g), usize::from(yes));
            }
            74380 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                let b = place(&mut g, &body(if yes { 1 } else { 4 }), B);
                go(&mut g, &[s, x]);
                block(&mut g, &[(b, x)]);
                let q = harm(&mut g);
                clean(&mut g);
                assert_eq!(g.battlefield.contains(&b), !yes);
                targets(&mut g, q, s, 1);
                resolve(&mut g, true);
                assert!(!g.battlefield.contains(&b));
                assert_eq!(
                    g.battlefield.iter().any(|&i| i != s
                        && g.current_has_subtype(i, Subtype::Cat)
                        && g.current_has_subtype(i, Subtype::Dragon)),
                    yes
                )
            }
            74406 => {
                let x = place(&mut g, &c.def, A);
                assert!(g.current_subtypes(x).unwrap().is_empty());
                if yes {
                    named_a(&mut g, "Island", "basic");
                }
                let a = named_a(&mut g, "Kavu Scout", "domain");
                assert_eq!(power(&g, a), if yes { 1 } else { 0 });
            }
            74413 => {
                let s = place(&mut g, &c.def, B);
                let x = vanilla(&mut g);
                let w = filler(&mut g, B, T::Planeswalker, F);
                declare(
                    &mut g,
                    &[(
                        x,
                        if yes {
                            At::Player(B)
                        } else {
                            At::Planeswalker(w)
                        },
                    )],
                );
                g.refresh_continuous_state().unwrap();
                assert_eq!(power(&g, x), if yes { 2 } else { 3 });
                g.tap(s);
                g.refresh_continuous_state().unwrap();
                assert_eq!(power(&g, x), 3);
            }
            74468 => {
                let s = place(&mut g, &c.def, A);
                let n = power(&g, s);
                if yes {
                    g.add_counters(s, P, 1).unwrap();
                    set(&mut g, s, 4);
                    let x = vanilla(&mut g);
                    ping(&mut g, x, s);
                }
                enter(&mut g, &body(8));
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                let x = *g.battlefield.last().unwrap();
                assert_ne!(x, s);
                assert_eq!(g.object(x).unwrap().name, g.object(s).unwrap().name);
                assert_eq!(
                    (g.counter_count(x, P), g.damage_on(x), power(&g, x)),
                    (0, 0, n)
                )
            }
            74517 => {
                vanilla(&mut g);
                fighter(&mut g, B, Subtype::Elf);
                let s = kick(&mut g, c, yes);
                queue(&mut g, s, usize::from(yes));
                if yes {
                    resolve(&mut g, true)
                }
                assert!(g.battlefield.contains(&s));
                assert_eq!(
                    (hand(&g), g.player(B).unwrap().hand.len()),
                    (usize::from(yes), usize::from(yes))
                )
            }
            74554 => {
                let s = place(&mut g, &c.def, A);
                let x = place(&mut g, &unitless(), A);
                let y = vanilla(&mut g);
                let z = place(&mut g, &body(3), B);
                if yes {
                    g.add_counters(s, CounterType::Age, 1).unwrap();
                }
                let q = step(&mut g, A, Step::Draw);
                targets(&mut g, q, s, 1);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&x), yes);
                assert_eq!(g.battlefield.contains(&y), yes);
                assert_eq!(g.battlefield.contains(&z), !yes)
            }
            74569 => {
                let x = vanilla(&mut g);
                go(&mut g, &[x]);
                assert!(g.is_tapped(x));
                if yes {
                    g.combat = None;
                    g.turn.phase = Phase::NextMain;
                    g.turn.step = None;
                }
                spell(&mut g, c, vec![]);
                assert!(!g.is_tapped(x));
                assert_eq!(
                    g.turn_store.additional_phases.len(),
                    if yes { 2 } else { 0 }
                )
            }
            74574 => {
                let s = enter(&mut g, &c.def);
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.len(), 3);
                let x = token(&g, Subtype::Clue);
                let d = named("Disenchant", "remove");
                let k = g.create_object_from_definition(&d, A, Zone::Stack);
                g.push_to_stack(
                    StackEntry::new(k, A).with_targets(vec![Target::Object(if yes {
                        x
                    } else {
                        s
                    })]),
                );
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&x), !yes);
                assert!(g.battlefield.contains(&s))
            }
            74617 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                let y = vanilla(&mut g);
                grant(&mut g, x, S::lifelink());
                if yes {
                    grant(&mut g, y, S::lifelink())
                }
                go(&mut g, &[x, y]);
                block(&mut g, &[]);
                let mut q = harm(&mut g);
                ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert_eq!(g.player(A).unwrap().life, if yes { 26 } else { 23 });
                assert_eq!(count(&q, s), 1 + usize::from(yes))
            }
            74664 => {
                let s = place(&mut g, &c.def, A);
                let x = named_a(&mut g, "Ajani's Pridemate", "gain");
                let y = named_a(&mut g, "Stuffy Doll", "damage");
                let z = vanilla(&mut g);
                if yes {
                    grant(&mut g, z, S::lifelink());
                }
                struct Fight(ObjectId, ObjectId);
                impl DecisionMaker for Fight {
                    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                        vec![Target::Object(self.0), Target::Object(self.1)]
                    }
                }
                fund(&mut g, "g");
                let a = can(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Fight(z, y)).unwrap();
                resolve(&mut g, true);
                assert_eq!(g.damage_on(y), 3);
                let q = drain(&mut g);
                assert_eq!(count(&q, y), 2);
                assert_eq!(count(&q, x), usize::from(yes))
            }
            74721 => {
                let s = place(&mut g, &c.def, B);
                let x = vanilla(&mut g);
                grant(&mut g, x, S::trample());
                let b = place(&mut g, &body(1), B);
                go(&mut g, &[x]);
                let pair = [(b, x)];
                block(&mut g, if yes { &pair } else { &[] });
                harm(&mut g);
                assert_eq!(g.damage_on(s), if yes { 0 } else { 3 });
                assert_eq!(life(&g), if yes { 18 } else { 20 });
            }
            74727 => {
                let s = place(&mut g, &c.def, A);
                g.add_counters(
                    s,
                    CounterType::Named("phyresis".into()),
                    if yes { 4 } else { 3 },
                )
                .unwrap();
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_has_card_type(s, T::Creature), yes);
                g.move_object_by_effect(s, G).unwrap();
                queue(&mut g, s, usize::from(yes));
            }
            74732 => {
                let s = place(&mut g, &c.def, A);
                let d = named(
                    if yes {
                        "Greater Tanuki"
                    } else {
                        "Street Wraith"
                    },
                    "hand",
                );
                let x = g.create_object_from_definition(&d, A, H);
                fund(&mut g, "2gg");
                let a = can(&g, A, x).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert!(g.stack.last().unwrap().is_ability);
                assert_eq!(can(&g, A, s).is_some(), yes)
            }
            74755 => {
                let s = place(&mut g, &c.def, A);
                if yes {
                    place(&mut g, &c.def, B);
                }
                g.turn.active_player = B;
                filler(&mut g, B, T::Land, L);
                filler(&mut g, A, T::Land, L);
                for e in [Effect::draw(1), Effect::gain_life(3)] {
                    execute(&mut g, B, e);
                    queue(&mut g, s, usize::from(yes));
                    if yes {
                        resolve(&mut g, true)
                    }
                }
                assert_eq!(hand(&g), usize::from(yes));
                assert_eq!(g.player(A).unwrap().life, if yes { 23 } else { 20 });
            }
            74760 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                if !yes {
                    remove(&mut g, x)
                }
                let q = step(&mut g, A, Step::Upkeep);
                assert_eq!(stack(&mut g, q, s), 1);
                assert_eq!(g.stack.len(), usize::from(yes));
                if yes {
                    resolve(&mut g, true);
                    assert_eq!(power(&g, x), 2)
                }
            }
            74762 => {
                let s = place(&mut g, &c.def, A);
                let b = place(&mut g, &named("Wall of Souls", "damage"), B);
                go(&mut g, &[s]);
                block(&mut g, &[(b, s)]);
                let co = g.combat.clone().unwrap();
                g.turn.step = Some(Step::CombatDamage);
                let ev = ironsmith::execute_combat_damage_step(&mut g, &co, true);
                let mut q = TriggerQueue::new();
                ironsmith::queue_combat_damage_triggers(&mut g, &ev, &mut q);
                assert_eq!(count(&q, b), 0);
                assert_eq!(g.player(B).unwrap().library.len(), 1);
            }
            74772 => {
                let x = vanilla(&mut g);
                let s = place(&mut g, &c.def, A);
                attach(&mut g, s, x);
                vanilla(&mut g);
                let a = can(&g, A, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                resolve(&mut g, true);
                assert!(g.battlefield.contains(&s));
                assert_eq!(g.exile.len(), 1);
                clean(&mut g);
                assert!(!g.battlefield.contains(&s));
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            }
            74785 | 74788 => {
                let s = place(&mut g, &c.def, A);
                let x = g.create_object_from_definition(&named("Sol Ring", "mana"), B, F);
                g.set_summoning_sick(x);
                if yes {
                    g.remove_summoning_sickness(x);
                }
                let e = entry(&g, s, false, 0, vec![Target::Object(x)]);
                g.push_to_stack(e);
                if c.id == 74788 && !yes {
                    remove(&mut g, s)
                }
                resolve(&mut g, true);
                assert_eq!(
                    g.current_has_card_type(x, T::Creature),
                    c.id == 74785 || yes
                );
                if c.id == 74785 {
                    g.turn.priority_player = Some(B);
                    assert_eq!(mana(&g, B, x).is_some(), yes)
                }
            }
            74800 => {
                let x = fighter(&mut g, B, Subtype::Elf);
                if !yes {
                    set(&mut g, x, 2)
                }
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
                set(&mut g, x, if yes { 1 } else { 4 });
                resolve(&mut g, true);
                assert_eq!(g.current_controller(x), Some(if yes { A } else { B }))
            }
            74821 => {
                let s = place(&mut g, &c.def, A);
                let x = fighter(&mut g, B, Subtype::Merfolk);
                g.tap(x);
                fund(&mut g, "1w");
                let a = can(&g, A, s).unwrap();
                act(&mut g, A, a, &mut Pick(x)).unwrap();
                g.untap(x);
                if yes {
                    g.tap(x)
                }
                resolve(&mut g, true);
                ping(&mut g, s, x);
                assert_eq!(g.damage_on(x), u32::from(!yes))
            }
            74822 => {
                let x = filler(&mut g, B, T::Land, F);
                spell(&mut g, c, vec![Target::Object(x)]);
                let s = *g.battlefield.last().unwrap();
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                assert_eq!(g.current_controller(x), Some(A));
                if yes {
                    remove(&mut g, s)
                }
                assert_eq!(g.current_controller(x), Some(A));
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::Cleanup);
                ironsmith::turn::execute_cleanup_step(&mut g);
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.current_controller(x), Some(B))
            }
            74829 => {
                let s = enter(&mut g, &c.def);
                if !yes {
                    grant(&mut g, s, S::shroud())
                }
                let q = drain(&mut g);
                assert_eq!(stack(&mut g, q, s), 1);
                assert_eq!(g.stack.len(), usize::from(yes));
            }
            74833 | 74834 => {
                let s = place(&mut g, &c.def, A);
                g.create_object_from_definition(&body(1), A, H);
                execute(&mut g, A, Effect::discard(1));
                queue(&mut g, s, 1);
                fund(&mut g, "4");
                resolve(&mut g, yes);
                assert_eq!(g.battlefield.len(), 1 + usize::from(yes));
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if yes { 2 } else { 4 }
                );
            }
            74839 | 74840 => {
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let r = reqs(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
                assert!(r[0].legal_targets.contains(&Target::Player(B)));
                assert!(!r[0].legal_targets.contains(&Target::Player(A)));
                let mut e = StackEntry::new(s, A).with_targets(if yes {
                    vec![Target::Player(B)]
                } else {
                    vec![]
                });
                e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
                filler(&mut g, A, T::Land, L);
                for _ in 0..7 {
                    filler(&mut g, B, T::Land, L);
                }
                g.push_to_stack(e);
                resolve(&mut g, true);
                assert_eq!(hand(&g), 1);
                assert_eq!(g.player(B).unwrap().hand.len(), if yes { 7 } else { 0 });
            }
            74864 | 74952 => {
                struct Choices(Vec<PlayerId>, bool, bool);
                impl DecisionMaker for Choices {
                    fn decide_number(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::NumberContext,
                    ) -> u32 {
                        self.2 = true;
                        2.clamp(c.min, c.max)
                    }
                    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
                        if self.1 {
                            assert!(g.exile.is_empty());
                        }
                        // The energy choice precedes the player choices.
                        // Their prompts may all say "Perform the effect".
                        if !self.1 || self.2 {
                            self.0.push(c.player)
                        }
                        self.1 && c.can_accept
                    }
                }
                g = table(3);
                if yes {
                    g.turn.active_player = B;
                }
                let wheel = c.id == 74864;
                for p in [A, B, C] {
                    if wheel {
                        filler(&mut g, p, T::Land, H);
                        for _ in 0..2 {
                            filler(&mut g, p, T::Land, L);
                        }
                    } else if p != A {
                        let i = g.create_object_from_definition(
                            &named("Opt", "counter"),
                            p,
                            Zone::Stack,
                        );
                        g.push_to_stack(StackEntry::new(i, p));
                        g.player_mut(p)
                            .unwrap()
                            .mana_pool
                            .add(ManaSymbol::Colorless, 4);
                    }
                }
                let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(x, A));
                let mut dm = Choices(vec![], wheel, false);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                if wheel {
                    assert_eq!(dm.0, if yes { [B, C, A] } else { [A, B, C] });
                    assert_eq!(g.exile.len(), 3);
                    assert_eq!(hand(&g), 2)
                } else {
                    assert_eq!(dm.0, [B, C]);
                    assert!(g.stack.is_empty())
                }
            }
            74873 => {
                let s = place(&mut g, &c.def, A);
                let q = step(&mut g, B, Step::Upkeep);
                targets(&mut g, q, s, 1);
                if yes {
                    filler(&mut g, B, T::Land, H);
                }
                resolve(&mut g, true);
                assert_eq!(life(&g), if yes { 18 } else { 17 });
            }
            74874..=74876 => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Relic")
                    .card_types(vec![T::Creature, T::Artifact, T::Enchantment])
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .build();
                let x = vanilla(&mut g);
                let y = vanilla(&mut g);
                let b = place(&mut g, &d, A);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(
                    StackEntry::new(s, A).with_targets(vec![Target::Object(x), Target::Object(y)]),
                );
                if !yes {
                    remove(&mut g, b)
                }
                resolve(&mut g, true);
                for t in [x, y] {
                    assert_eq!(power(&g, t), 5);
                    assert_eq!(g.current_has_static_ability_id(t, K::Lifelink), yes)
                }
                if yes {
                    assert!(!g.current_has_static_ability_id(b, K::Lifelink))
                }
            }
            74880 => {
                struct Order(Vec<PlayerId>, bool);
                impl DecisionMaker for Order {
                    fn decide_order(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::OrderContext,
                    ) -> Vec<ObjectId> {
                        assert_eq!(c.items.len(), 2);
                        self.0.push(c.player);
                        let mut xs: Vec<_> = c.items.iter().map(|a| a.0).collect();
                        if self.1 {
                            xs.reverse()
                        }
                        xs
                    }
                }
                let s = place(&mut g, &c.def, A);
                for p in [A, B] {
                    filler(&mut g, p, T::Land, L);
                    filler(&mut g, p, T::Artifact, L);
                }
                let e = entry(&g, s, true, 0, vec![]);
                g.push_to_stack(e);
                let mut dm = Order(vec![], yes);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                for p in [A, B] {
                    assert!(dm.0.contains(&p));
                    assert_eq!(g.player(p).unwrap().graveyard.len(), 2)
                }
            }
            74895 => {
                use ironsmith::special_actions::{SpecialAction, TurnFaceUpMethod, perform};
                let s = place(&mut g, &c.def, A);
                g.set_face_down(s);
                let b = place(&mut g, &body(1), B);
                go(&mut g, &[s]);
                block(&mut g, &[(b, s)]);
                if yes {
                    fund(&mut g, "2w");
                    perform(
                        SpecialAction::TurnFaceUp {
                            permanent_id: s,
                            method: TurnFaceUpMethod::TurnFaceUpAbility,
                        },
                        &mut g,
                        A,
                        &mut First,
                    )
                    .unwrap();
                    assert!(g.current_has_static_ability_id(s, K::Flying))
                }
                harm(&mut g);
                assert_eq!(g.damage_on(s), 1);
                assert!(g.damage_on(b) >= 2);
                assert_eq!(life(&g), 20)
            }
            74896 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                last_ability(&mut g, s, vec![Target::Object(x)]);
                if yes {
                    last_ability(&mut g, s, vec![Target::Object(x)])
                }
                fund(&mut g, "2");
                go(&mut g, &[x]);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), u32::from(!yes))
            }
            74920 => {
                let x = named_a(&mut g, "Suntail Hawk", "flying");
                if yes {
                    let a = named_a(&mut g, "Hyena Umbra", "armor");
                    attach(&mut g, a, x);
                }
                let s = enter(&mut g, &c.def);
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&x), yes);
                assert_eq!(g.counter_count(s, P), u32::from(!yes))
            }
            74989 => {
                struct Encode(ObjectId, bool);
                impl DecisionMaker for Encode {
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        if let Some(o) = c
                            .options
                            .iter()
                            .find(|o| o.legal && o.object_id == Some(self.0))
                        {
                            assert_eq!(hand(g), 2);
                            self.1 = true;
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
                        if c.candidates.iter().any(|a| a.legal && a.id == self.0) {
                            assert_eq!(hand(g), 2);
                            self.1 = true;
                            vec![self.0]
                        } else {
                            First.decide_objects(g, c)
                        }
                    }
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                }
                let x = vanilla(&mut g);
                vanilla(&mut g);
                for p in [A, B] {
                    for _ in 0..2 {
                        filler(&mut g, p, T::Land, L);
                    }
                }
                for _ in 0..2 {
                    filler(&mut g, if yes { A } else { B }, T::Land, H);
                }
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A));
                let mut dm = Encode(x, false);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(dm.1);
                assert_eq!(g.exile.len(), 1)
            }
            75004 => {
                let s = place(&mut g, &c.def, A);
                for _ in 0..4 {
                    filler(&mut g, B, T::Land, H);
                }
                go(&mut g, &[s]);
                block(&mut g, &[]);
                let q = harm(&mut g);
                targets(&mut g, q, s, 1);
                assert!(g.battlefield.contains(&s));
                assert_eq!(g.player(B).unwrap().poison_counters, 1);
                g.player_mut(B).unwrap().poison_counters = 3;
                resolve(&mut g, yes);
                assert_eq!(g.battlefield.contains(&s), !yes);
                assert_eq!(g.player(B).unwrap().hand.len(), if yes { 1 } else { 4 })
            }
            75006..=75008 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                attach(&mut g, s, x);
                go(&mut g, &[x]);
                block(&mut g, &[]);
                let q = harm(&mut g);
                targets(&mut g, q, s, 1);
                resolve(&mut g, true);
                let y = g.create_object_from_definition(&named("Raging Goblin", "late"), B, G);
                if yes {
                    fund(&mut g, "u");
                }
                assert!(can(&g, A, y).is_none());
                g.combat = None;
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
                g.turn.priority_player = Some(A);
                let a = can(&g, A, y);
                assert_eq!(a.is_some(), yes);
                if yes {
                    act(&mut g, A, a.unwrap(), &mut First).unwrap();
                    resolve(&mut g, true);
                    assert!(
                        g.battlefield
                            .iter()
                            .any(|&i| g.object(i).unwrap().name == "Raging Goblin"
                                && g.current_controller(i) == Some(A))
                    )
                }
            }
            75018 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                filler(&mut g, A, T::Land, L);
                let a = can(&g, A, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                resolve(&mut g, true);
                let y = vanilla(&mut g);
                let t = if yes { x } else { y };
                g.move_object_by_effect(t, G).unwrap();
                queue(&mut g, t, usize::from(yes));
                if yes {
                    resolve(&mut g, true);
                    assert_eq!(
                        g.battlefield.iter().filter(|&&i| g.is_face_down(i)).count(),
                        1
                    )
                }
            }
            75034 => {
                let s = place(&mut g, &c.def, A);
                for _ in 0..2 {
                    vanilla(&mut g);
                }
                for _ in 0..if yes { 3 } else { 1 } {
                    fighter(&mut g, A, Subtype::Elf);
                }
                let a = mana(&g, A, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if yes { 3 } else { 2 }
                )
            }
            75074 => {
                struct Two(ObjectId, ObjectId, bool);
                impl DecisionMaker for Two {
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        let id = if self.2 && g.counter_count(self.0, CounterType::Stun) > 0 {
                            self.1
                        } else {
                            self.0
                        };
                        if c.candidates.iter().any(|a| a.id == id && a.legal) {
                            vec![id]
                        } else {
                            First.decide_objects(g, c)
                        }
                    }
                    fn decide_options(
                        &mut self,
                        g: &GameState,
                        c: &SelectOptionsContext,
                    ) -> Vec<usize> {
                        let id = if self.2 && g.counter_count(self.0, CounterType::Stun) > 0 {
                            self.1
                        } else {
                            self.0
                        };
                        if let Some(o) = c
                            .options
                            .iter()
                            .find(|a| a.object_id == Some(id) && a.legal)
                        {
                            vec![o.index]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                }
                let x = vanilla(&mut g);
                let y = vanilla(&mut g);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(
                    StackEntry::new(s, A).with_targets(vec![Target::Object(x), Target::Object(y)]),
                );
                resolve_stack_entry_with(&mut g, &mut Two(x, y, yes))
                    .unwrap()
                    .expect_complete();
                assert!(g.is_tapped(x) && g.is_tapped(y));
                assert_eq!(
                    (
                        g.counter_count(x, CounterType::Stun),
                        g.counter_count(y, CounterType::Stun)
                    ),
                    if yes { (1, 1) } else { (2, 0) }
                )
            }
            75083 => {
                let s = place(&mut g, &c.def, A);
                let a = named_a(&mut g, "Holy Strength", "aura");
                attach(&mut g, a, s);
                execute(
                    &mut g,
                    A,
                    Effect::destroy_all(if yes {
                        ironsmith::ObjectFilter::permanent()
                    } else {
                        ironsmith::ObjectFilter::creature()
                    }),
                );
                clean(&mut g);
                assert!(!g.battlefield.contains(&s) && !g.battlefield.contains(&a));
                queue(&mut g, s, usize::from(yes));
                if yes {
                    resolve(&mut g, true);
                    assert_eq!(life(&g), 19)
                }
            }
            75085 => {
                let b = fighter(&mut g, B, Subtype::Elf);
                let n = if yes { 2 } else { 1 };
                let d = CardDefinitionBuilder::new(CardId::new(), "Food")
                    .card_types(vec![T::Artifact])
                    .subtypes(vec![Subtype::Food])
                    .build();
                for _ in 0..n {
                    g.create_token_object_from_definition(&d, A, F);
                }
                let s = enter(&mut g, &c.def);
                aimed(&mut g, s, b);
                for _ in 0..n {
                    let a = can(&g, A, s).unwrap();
                    act(&mut g, A, a, &mut First).unwrap();
                }
                assert_eq!(g.stack.len(), n + 1);
                for _ in 0..n {
                    resolve(&mut g, true)
                }
                assert_eq!(g.counter_count(s, P), n as u32);
                resolve(&mut g, true);
                assert_eq!(g.damage_on(b), 3 + n as u32)
            }
            75103 => {
                filler(&mut g, B, T::Artifact, F);
                let x = g.create_object_from_definition(&c.def, A, H);
                let k = g.object(x).unwrap().stable_id;
                let receipt = g
                    .move_object_with_etb_processing_with_initial_counters_with_dm(
                        x,
                        F,
                        if yes { vec![(P, 1)] } else { vec![] },
                        &mut First,
                    )
                    .unwrap();
                assert!(!receipt.pending && receipt.programs.is_empty());
                let s = g.find_object_by_stable_id(k).unwrap();
                clean(&mut g);
                assert_eq!(g.counter_count(s, P), 0);
                assert_eq!(
                    g.counter_count(s, CounterType::MinusOneMinusOne),
                    u32::from(!yes)
                );
                fund(&mut g, "g");
                assert_eq!(can(&g, A, s).is_some(), !yes)
            }
            75112 => {
                let s = place(&mut g, &c.def, A);
                let p = if yes { A } else { B };
                for _ in 0..3 {
                    filler(&mut g, p, T::Land, L);
                }
                let x = filler(&mut g, p, T::Artifact, H);
                let k = g.object(x).unwrap().stable_id;
                execute(&mut g, p, Effect::shuffle_library());
                assert_eq!(g.player(p).unwrap().hand.len(), 1);
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                assert!(g.player(p).unwrap().hand.is_empty());
                assert_eq!(
                    g.player(p).unwrap().library.last().copied(),
                    g.find_object_by_stable_id(k)
                )
            }
            75120 => {
                let s = enter(&mut g, &c.def);
                assert_eq!(g.counter_count(s, P), 6);
                if yes {
                    g.remove_counters(s, P, 6, None, None).unwrap();
                    g.add_counters(s, P, 1).unwrap();
                }
                let q = step(&mut g, A, Step::Upkeep);
                targets(&mut g, q, s, 1);
                resolve(&mut g, true);
                assert_eq!(g.counter_count(s, P), if yes { 0 } else { 5 })
            }
            75141 => {
                let s = place(&mut g, &c.def, A);
                let d = named(
                    if yes {
                        "Kavu Titan"
                    } else {
                        "Walking Ballista"
                    },
                    "free",
                );
                g.create_object_from_definition(&d, A, H);
                fund(&mut g, "2g");
                let q = step(&mut g, A, Step::Upkeep);
                targets(&mut g, q, s, 1);
                struct Kicker;
                impl DecisionMaker for Kicker {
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
                            .find(|o| o.legal && o.description.to_lowercase().contains("kicker"))
                        {
                            vec![o.index]
                        } else {
                            First.decide_options(g, c)
                        }
                    }
                }
                resolve_stack_entry_with(&mut g, &mut Kicker)
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.stack.len(), 1);
                let x = g.stack.last().unwrap().object_id;
                let k = g.object(x).unwrap().stable_id;
                resolve(&mut g, true);
                let x = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.counter_count(x, P), if yes { 3 } else { 0 })
            }
            75142 => {
                let x = named_a(&mut g, "Island", "blue");
                if yes {
                    let s = place(&mut g, &c.def, A);
                    attach(&mut g, s, x);
                }
                let pool = named_a(&mut g, "Reflecting Pool", "types");
                let a = mana(&g, A, pool).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                let elf = g.create_object_from_definition(&named("Llanowar Elves", "green"), A, H);
                // Inspect only the Pool's output. The untapped Island is
                // otherwise also considered when quoting the Elf's cost.
                assert_eq!(g.player(A).unwrap().mana_pool.green, 0);
                assert_eq!(g.player(A).unwrap().mana_pool.blue, 1);
                let mut isolated = g.clone();
                isolated.tap(x);
                assert!(can(&isolated, A, elf).is_none());
                let a = mana(&g, A, x).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 2 + u32::from(yes));
                assert_eq!(can(&g, A, elf).is_some(), yes)
            }
            75152 => {
                let x = vanilla(&mut g);
                g.player_mut(if yes { A } else { B })
                    .unwrap()
                    .mana_pool
                    .add(ManaSymbol::Colorless, 2);
                spell(&mut g, c, vec![Target::Object(x)]);
                assert_eq!(power(&g, x), 4);
                assert_eq!(
                    g.player(if yes { A } else { B }).unwrap().mana_pool.total(),
                    0
                )
            }
            75160 => {
                let s = place(&mut g, &c.def, A);
                let candidate =
                    g.create_object_from_definition(&body(if yes { 4 } else { 2 }), A, L);
                fund(&mut g, "1");
                cast(&mut g, A, &body(2));
                resolve(&mut g, true);
                let x = *g.battlefield.last().unwrap();
                queue(&mut g, s, 1);
                set(&mut g, x, 4);
                remove(&mut g, x);
                resolve_stack_entry_with(&mut g, &mut Pick(candidate))
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.battlefield.len(), 1 + usize::from(yes));
            }
            75161 | 75162 => {
                let s = place(&mut g, &c.def, A);
                let (d, other) = if c.id == 75161 {
                    (
                        body(2),
                        CardDefinitionBuilder::new(CardId::new(), "Search")
                            .card_types(vec![T::Creature])
                            .power_toughness(PowerToughness::fixed(if yes { 1 } else { 2 }, 3))
                            .build(),
                    )
                } else {
                    let d = named("Triskelion", "counters");
                    (d.clone(), if yes { body(4) } else { d })
                };
                let x = g.create_object_from_definition(&other, A, L);
                fund(&mut g, "6");
                cast(&mut g, A, &d);
                resolve(&mut g, true);
                let entering = *g.battlefield.last().unwrap();
                assert_eq!(power(&g, entering), if c.id == 75161 { 2 } else { 4 });
                queue(&mut g, s, 1);
                resolve_stack_entry_with(&mut g, &mut Pick(x))
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.battlefield.len(), 2 + usize::from(yes));
            }
            _ => unreachable!(),
        }
    }
}
