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
use ironsmith::{CastingMethod, ChooseSpec as Ch, ManaSymbol};
fn alt(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:CastingMethod::Alternative(_),..} if *spell_id==x))
}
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
fn extra(g: &mut GameState, s: ObjectId) {
    if g.stack.len() == 1 {
        let q = drain(g);
        assert_eq!(stack(g, q, s), 1);
    }
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack.last().unwrap().object_id, s);
    resolve(g, true)
}
fn token(g: &GameState, t: Subtype) -> ObjectId {
    *g.battlefield
        .iter()
        .find(|&&x| g.current_has_subtype(x, t))
        .unwrap()
}
pub(super) fn run(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        match c.id {
            73448 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                let found = g.create_object_from_definition(&named("Raging Goblin", "cheap"), A, L);
                if yes {
                    last_ability(&mut g, s, vec![])
                }
                let id = g.create_object_from_definition(&named("Gemrazer", "mutation"), A, H);
                fund(&mut g, "1gg");
                let a = alt(&g, id).unwrap();
                act(&mut g, A, a, &mut Pick(x)).unwrap();
                assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
                if yes {
                    assert_eq!(g.stack.len(), 2);
                    resolve_stack_entry_with(&mut g, &mut Pick(found))
                        .unwrap()
                        .expect_complete();
                }
                assert_eq!(g.battlefield.len(), 2 + usize::from(yes));
                assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
            }
            73642 => {
                let s = place(&mut g, &c.def, A);
                g.set_chosen_named_option(s, if yes { "Lightning Storm" } else { "Opt" }.into());
                let x = g.create_object_from_definition(
                    &named("Lightning Storm", "storm"),
                    A,
                    Zone::Stack,
                );
                g.push_to_stack(StackEntry::new(x, A).with_targets(vec![Target::Player(B)]));
                execute(&mut g, A, Effect::copy_spell(Ch::SpecificObject(x)));
                let y = g.stack.last().unwrap().object_id;
                assert_ne!(x, y);
                filler(&mut g, A, T::Land, H);
                assert_eq!(can(&g, A, y).is_some(), !yes);
            }
            73806 => {
                let s = place(&mut g, &c.def, A);
                // Keep both legendary permanents through state-based actions.
                // The original must still be a legal target for the second activation.
                let x = place(&mut g, &named("Chainer, Nightmare Adept", "copy"), B);
                g.add_counters(x, P, 1).unwrap();
                let copy = |g: &mut GameState| {
                    fund(g, "1");
                    let action = can(g, A, s).expect("Volrath can activate the copy ability");
                    act(g, A, action, &mut Pick(x)).unwrap();
                    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
                    resolve(g, true);
                    assert_eq!(g.current_power(s), Some(7));
                    assert!(g.battlefield.contains(&x));
                };
                copy(&mut g);
                for _ in 0..2 {
                    filler(&mut g, A, T::Land, H);
                }
                let a = can(&g, A, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                resolve(&mut g, true);
                assert_eq!(hand(&g), 1);
                assert!(can(&g, A, s).is_none());
                if yes {
                    copy(&mut g);
                }
                let fresh = can(&g, A, s);
                assert_eq!(fresh.is_some(), yes);
                if let Some(a) = fresh {
                    act(&mut g, A, a, &mut First).unwrap();
                    resolve(&mut g, true);
                    assert_eq!(hand(&g), 0);
                }
            }
            73828 | 73845 => {
                let s = place(&mut g, &c.def, A);
                if c.id == 73828 || !yes {
                    g.tap(s);
                }
                let mut q = TriggerQueue::new();
                TurnRunner::from_state_for_sync(State::EndStep)
                    .advance(&mut g, &mut q)
                    .unwrap();
                if c.id == 73828 {
                    let x = filler(&mut g, A, T::Artifact, F);
                    g.tap(x);
                    let t = if yes { s } else { x };
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(t)).unwrap();
                    resolve(&mut g, true);
                    assert_eq!((g.is_tapped(s), g.is_tapped(x)), (!yes, yes));
                } else {
                    targets(&mut g, q, s, usize::from(yes));
                    if yes {
                        let mut h = g.clone();
                        resolve(&mut h, true);
                        assert!(!h.battlefield.contains(&s));
                        g.tap(s);
                        resolve(&mut g, true);
                    }
                    assert!(g.battlefield.contains(&s));
                }
            }
            73848 => {
                let x = g.create_object_from_definition(
                    &named(
                        if yes {
                            "Elvish Visionary"
                        } else {
                            "Triskelion"
                        },
                        "chosen",
                    ),
                    B,
                    G,
                );
                filler(&mut g, A, T::Land, L);
                let i = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let k = g.object(i).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(i, A));
                resolve_stack_entry_with(&mut g, &mut Pick(x))
                    .unwrap()
                    .expect_complete();
                let s = g.find_object_by_stable_id(k).unwrap();
                assert!(
                    g.current_has_subtype(s, Subtype::Klingon)
                        && g.current_has_subtype(s, Subtype::Spy)
                        && g.current_has_static_ability_id(s, K::Menace)
                );
                if yes {
                    queue(&mut g, s, 1);
                    resolve(&mut g, true);
                    assert_eq!(hand(&g), 1)
                } else {
                    assert_eq!(g.counter_count(s, P), 3)
                }
            }
            73849 | 73920 => {
                let s = place(&mut g, &c.def, A);
                filler(&mut g, A, T::Land, L);
                fund(&mut g, "1g");
                if yes {
                    let t = s;
                    cast(&mut g, A, &named("Rancor", "aura"));
                    assert_eq!(g.stack[0].targets, vec![Target::Object(t)]);
                    extra(&mut g, s);
                } else {
                    cast(&mut g, A, &body(1));
                    assert_eq!(g.stack.len(), 1);
                }
                if c.id == 73849 {
                    assert_eq!(hand(&g), usize::from(yes))
                } else if yes {
                    let x = token(&g, Subtype::Sculpture);
                    assert!(
                        g.current_has_subtype(x, Subtype::Treasure)
                            && g.current_has_card_type(x, T::Artifact)
                            && g.current_has_card_type(x, T::Creature)
                    )
                } else {
                    assert_eq!(g.battlefield.len(), 1)
                }
            }
            73859 => {
                let s = place(&mut g, &c.def, A);
                g.add_counters(s, P, 3).unwrap();
                let x = fighter(&mut g, B, Subtype::Elf);
                let e = entry(&g, s, false, 0, vec![Target::Object(x)])
                    .with_chosen_modes(Some(vec![1]));
                g.push_to_stack(e);
                let mut h = g.clone();
                resolve(&mut h, true);
                assert_eq!(h.damage_on(x), 3);
                if yes {
                    remove(&mut g, s)
                } else {
                    grant(&mut g, x, S::shroud())
                }
                resolve(&mut g, true);
                assert_eq!(g.damage_on(x), 0);
                if !yes {
                    assert_eq!(g.counter_count(s, P), 3);
                    assert_eq!(g.damage_on(s), 0)
                }
            }
            73874 => {
                place(&mut g, &c.def, A);
                let x = g.create_object_from_definition(&body(1), if yes { A } else { B }, H);
                let k = g.object(x).unwrap().stable_id;
                let receipt = g
                    .move_object_with_etb_processing_with_initial_counters_with_dm(
                        x,
                        F,
                        vec![(P, 4)],
                        &mut First,
                    )
                    .unwrap();
                assert!(!receipt.pending && receipt.programs.is_empty());
                assert_eq!(
                    g.counter_count(g.find_object_by_stable_id(k).unwrap(), P),
                    if yes { 8 } else { 2 }
                );
            }
            73880 | 73881 => {
                let s = place(&mut g, &c.def, A);
                let x = fighter(&mut g, B, Subtype::Elf);
                if c.id == 73880 || yes {
                    go(&mut g, &[s]);
                    block(&mut g, &[(x, s)]);
                }
                fund(&mut g, "u");
                let a = can(&g, A, s).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                let gone = c.id == 73880 && yes;
                if gone {
                    remove(&mut g, s)
                }
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().library.len(), usize::from(!gone));
                assert_eq!(
                    g.player(B).unwrap().library.len(),
                    usize::from(c.id == 73880 || yes)
                );
            }
            73897 | 73898 => {
                let s = place(&mut g, &c.def, A);
                last_ability(&mut g, s, vec![]);
                let mut x = token(&g, Subtype::Assassin);
                assert_eq!(g.battlefield.len(), 4);
                if c.id == 73898 {
                    execute(&mut g, A, Effect::create_token_copy(Ch::SpecificObject(x)));
                    assert_eq!(g.battlefield.len(), 5);
                    x = *g.battlefield.last().unwrap();
                }
                let p = if yes {
                    change(&mut g, x, Modification::ChangeController(B));
                    g.turn.active_player = B;
                    A
                } else {
                    B
                };
                g.remove_summoning_sickness(x);
                declare(&mut g, &[(x, At::Player(p))]);
                block(&mut g, &[]);
                let q = harm(&mut g);
                assert_eq!(g.player(p).unwrap().life, 19);
                targets(&mut g, q, x, 1);
                resolve(&mut g, true);
                assert!(g.player(p).unwrap().has_lost);
            }
            73918 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                if yes {
                    last_ability(&mut g, s, vec![])
                }
                g.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![Effect::deal_damage(1, Ch::SpecificPlayer(B))],
                ));
                resolve(&mut g, true);
                assert_eq!(life(&g), 19);
                queue(&mut g, x, usize::from(yes));
                if yes {
                    resolve(&mut g, true);
                    assert!(g.player(B).unwrap().has_lost)
                }
            }
            73923 => {
                let s = place(&mut g, &c.def, A);
                let x = place(&mut g, &named("Krenko, Mob Boss", "legend"), B);
                let k = g.object(x).unwrap().stable_id;
                g.move_object_by_effect(x, G).unwrap();
                fund(&mut g, "1");
                queue(&mut g, s, 1);
                resolve(&mut g, yes);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.battlefield.contains(&y), yes);
                if yes {
                    assert!(
                        g.current_has_supertype(y, ironsmith::Supertype::Legendary)
                            && g.current_has_card_type(y, T::Artifact)
                            && g.current_has_subtype(y, Subtype::Treasure)
                    );
                    assert!(
                        !g.current_has_card_type(y, T::Creature)
                            && !g.current_has_subtype(y, Subtype::Goblin)
                    );
                    assert!(
                        g.current_abilities(y)
                            .unwrap()
                            .iter()
                            .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
                            .count()
                            >= 2
                    )
                }
            }
            73930 => {
                let s = place(&mut g, &c.def, A);
                let x = named_a(&mut g, "Walking Atlas", "artifact");
                let pump = |g: &mut GameState| {
                    g.add_counters(x, P, 1).unwrap();
                    let i = g.create_object_from_definition(
                        &named("Giant Growth", "boost"),
                        A,
                        Zone::Stack,
                    );
                    g.push_to_stack(StackEntry::new(i, A).with_targets(vec![Target::Object(x)]));
                    resolve(g, true);
                };
                if yes {
                    pump(&mut g)
                }
                last_ability(&mut g, s, vec![Target::Object(x)]);
                if !yes {
                    pump(&mut g)
                }
                assert_eq!(power(&g, x), 13);
            }
            73939 => {
                place(&mut g, &c.def, A);
                let p = if yes { A } else { B };
                g.turn.active_player = p;
                g.turn.priority_player = Some(p);
                let x = g.create_object_from_definition(&named("Opt", "instant"), p, H);
                let y = g.create_object_from_definition(&named("Gingerbrute", "construct"), p, H);
                g.player_mut(p).unwrap().mana_pool.add(ManaSymbol::Blue, 1);
                assert!(can(&g, p, x).is_none());
                assert!(can(&g, p, y).is_some());
                g.player_mut(p)
                    .unwrap()
                    .mana_pool
                    .add(ManaSymbol::Colorless, 1);
                assert!(can(&g, p, x).is_some());
            }
            73957 => {
                named_a(&mut g, "Sphere of Resistance", "tax");
                if yes {
                    let s = enter(&mut g, &c.def);
                    queue(&mut g, s, 1);
                    resolve(&mut g, true)
                }
                let x = g.create_object_from_definition(&named("Gingerbrute", "construct"), A, H);
                assert_eq!(
                    g.object(x)
                        .unwrap()
                        .mana_cost
                        .as_ref()
                        .unwrap()
                        .mana_value(),
                    1
                );
                assert!(can(&g, A, x).is_none());
                fund(&mut g, "1");
                assert_eq!(can(&g, A, x).is_some(), yes);
                fund(&mut g, "1");
                assert!(can(&g, A, x).is_some());
            }
            73959 => {
                for _ in 0..8 {
                    filler(&mut g, A, T::Land, G);
                }
                for _ in 0..3 {
                    filler(&mut g, A, T::Land, L);
                }
                let t = vanilla(&mut g);
                let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(
                    StackEntry::new(x, A)
                        .with_chosen_modes(Some(vec![0, 2]))
                        .with_targets(vec![Target::Object(t)]),
                );
                if !yes {
                    remove(&mut g, t)
                }
                resolve(&mut g, true);
                assert_eq!(hand(&g), if yes { 2 } else { 0 });
                assert_eq!(g.player(A).unwrap().library.len(), if yes { 0 } else { 3 });
            }
            73977 => {
                let t = g.create_object_from_definition(&body(1), A, G);
                let y = g.create_object_from_definition(&body(2), A, G);
                let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let mut ts = vec![Target::Object(t)];
                if yes {
                    ts.push(Target::Object(y));
                }
                g.push_to_stack(StackEntry::new(x, A).with_targets(ts));
                if yes {
                    remove(&mut g, y)
                }
                resolve(&mut g, true);
                assert_eq!(hand(&g), 1);
                assert!(g.battlefield.is_empty())
            }
            73990 | 74086 => {
                let x = if c.id == 74086 && !yes {
                    let x = g.create_object_from_definition(&c.def, A, F);
                    g.set_summoning_sick(x);
                    x
                } else {
                    place(&mut g, &c.def, A)
                };
                ready(&mut g);
                assert!(!ironsmith::can_attack(g.object(x).unwrap(), &g));
                if c.id == 74086 || yes {
                    last_ability(&mut g, x, vec![])
                }
                assert_eq!(ironsmith::can_attack(g.object(x).unwrap(), &g), yes);
            }
            74016 | 74026 | 74027 => {
                use ironsmith::special_actions::{RoomDoor, SpecialAction, perform};
                for face in &c.faces {
                    g.register_linked_face_definition(face);
                }
                let old = g.create_object_from_definition(&c.def, A, G);
                let k = g.object(old).unwrap().stable_id;
                execute(
                    &mut g,
                    A,
                    Effect::new(ironsmith::effects::MoveToZoneEffect::new(
                        Ch::SpecificObject(old),
                        F,
                        false,
                    )),
                );
                let s = g.find_object_by_stable_id(k).unwrap();
                assert!(g.room_has_no_unlocked_door(s));
                fund(&mut g, "9gggg");
                perform(
                    SpecialAction::UnlockRoomDoor {
                        room_id: s,
                        door: if c.id == 74016 {
                            RoomDoor::Linked
                        } else {
                            RoomDoor::Current
                        },
                    },
                    &mut g,
                    A,
                    &mut First,
                )
                .unwrap();
                if c.id == 74016 {
                    queue(&mut g, s, 1);
                    resolve(&mut g, true);
                    let x = if yes {
                        g.create_token_object_from_definition(&body(1), A, F)
                    } else {
                        vanilla(&mut g)
                    };
                    // Submit the move through the replacement pipeline.
                    let key = g.object(x).unwrap().stable_id;
                    execute(&mut g, A, Effect::move_to_zone(Ch::SpecificObject(x), G, false));
                    let after = g.find_object_by_stable_id(key).unwrap();
                    assert_eq!(g.object(after).unwrap().zone, if yes { G } else { Zone::Exile });
                    assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(yes));
                } else {
                    let x = g.create_object_from_definition(
                        &named("Tranquil Thicket", "cycling"),
                        A,
                        G,
                    );
                    let play = |g: &GameState| {
                        ironsmith::compute_legal_actions(g, A)
                            .unwrap()
                            .contains(&LegalAction::PlayLand { land_id: x })
                    };
                    assert!(play(&g));
                    if c.id == 74026 {
                        assert!(can(&g, A, x).is_none());
                        let y = g.move_object_by_effect(x, H).unwrap();
                        assert!(can(&g, A, y).is_some())
                    } else {
                        if yes {
                            ready(&mut g)
                        } else {
                            let y = filler(&mut g, A, T::Land, H);
                            act(&mut g, A, LegalAction::PlayLand { land_id: y }, &mut First)
                                .unwrap();
                        }
                        assert!(!play(&g))
                    }
                }
            }
            74037 => {
                named_a(&mut g, "Wastes", "basic");
                let x = g.create_object_from_definition(&c.def, A, if yes { F } else { G });
                assert_eq!(power(&g, x), if yes { 5 } else { 4 });
            }
            74039 | 74181 => {
                if yes {
                    let d = if c.id == 74039 {
                        c.def.clone()
                    } else {
                        named("Gingerbrute", "both")
                    };
                    place(&mut g, &d, B);
                } else {
                    vanilla(&mut g);
                }
                let d = if c.id == 74181 {
                    c.def.clone()
                } else {
                    named("War Report", "life")
                };
                let x = g.create_object_from_definition(&d, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(x, A));
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().life, if yes { 22 } else { 21 });
            }
            74053 => {
                let s = place(&mut g, &c.def, B);
                let x = vanilla(&mut g);
                let b = fighter(&mut g, B, if yes { Subtype::Wall } else { Subtype::Elf });
                go(&mut g, &[x]);
                let q = block(&mut g, &[(s, x), (b, x)]);
                targets(&mut g, q, s, usize::from(yes));
                assert!(!g.current_has_static_ability_id(s, K::Banding));
                if yes {
                    resolve(&mut g, true)
                }
                assert_eq!(g.current_has_static_ability_id(s, K::Banding), yes)
            }
            74062 => {
                g = table(3);
                for t in [T::Land, T::Artifact] {
                    filler(&mut g, A, t, L);
                }
                let s = enter(&mut g, &c.def);
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                assert_eq!(g.exile.len(), 2);
                for &x in &g.exile {
                    assert!(g.is_face_down(x));
                    assert!(!g.can_player_look_at_face_down_exiled_card(x, A));
                }
                vanilla(&mut g);
                if yes {
                    place(&mut g, &body(1), A);
                }
                end(&mut g);
                assert_eq!(hand(&g), usize::from(yes));
                assert_eq!(g.exile.len(), 2 - usize::from(yes));
            }
            74065 => {
                let s = place(&mut g, &c.def, B);
                let x = vanilla(&mut g);
                let a = named_a(
                    &mut g,
                    if yes { "Rancor" } else { "Bonesplitter" },
                    "attach",
                );
                attach(&mut g, a, x);
                ping(&mut g, x, s);
                assert_eq!(g.damage_on(s), u32::from(!yes))
            }
            74066 => {
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                if yes {
                    ping(&mut g, x, s);
                    ping(&mut g, x, s);
                    assert_eq!(g.damage_on(s), 2)
                }
                end(&mut g);
                assert_eq!(
                    g.counter_count(s, CounterType::PlusZeroPlusOne),
                    u32::from(yes)
                )
            }
            74073 => {
                let s = place(&mut g, &c.def, B);
                let x = vanilla(&mut g);
                go(&mut g, &[x]);
                block(&mut g, &[]);
                let way = named("Harm's Way", "redirect");
                let k = g.create_object_from_definition(&way, B, Zone::Stack);
                let r = reqs(&g, way.spell_effect.as_ref().unwrap(), B, Some(k), None);
                let mut e = StackEntry::new(k, B).with_targets(vec![Target::Object(s)]);
                e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
                g.push_to_stack(e);
                resolve_stack_entry_with(&mut g, &mut Pick(x))
                    .unwrap()
                    .expect_complete();
                if yes {
                    let q = harm(&mut g);
                    assert_eq!(g.damage_on(s), 2);
                    targets(&mut g, q, s, 1);
                    resolve(&mut g, true);
                    assert_eq!(g.player(A).unwrap().life, 18)
                } else {
                    g.push_to_stack(StackEntry::ability(
                        x,
                        A,
                        vec![Effect::deal_damage(2, Ch::SpecificPlayer(B))],
                    ));
                    resolve(&mut g, true);
                    assert_eq!(g.damage_on(s), 2);
                    queue(&mut g, s, 0)
                }
            }
            74087 => {
                let s = place(&mut g, &c.def, A);
                let x = g.create_object_from_definition(
                    &named("Environmental Sciences", "lesson"),
                    A,
                    if yes { G } else { H },
                );
                g.move_object_by_effect(s, G).unwrap();
                queue(&mut g, s, usize::from(yes));
                if yes {
                    let mut h = g.clone();
                    resolve(&mut h, true);
                    assert_eq!(h.player(A).unwrap().life, 22);
                    remove(&mut g, x);
                    resolve(&mut g, true)
                }
                assert_eq!(g.player(A).unwrap().life, 20)
            }
            74092 => {
                let s = place(&mut g, &c.def, A);
                for _ in 0..2 {
                    filler(&mut g, A, T::Land, L);
                }
                if yes {
                    let x = vanilla(&mut g);
                    g.move_object_by_effect(x, L).unwrap();
                } else {
                    execute(&mut g, A, Effect::scry(1))
                }
                queue(&mut g, s, usize::from(yes));
                if yes {
                    resolve(&mut g, true);
                    assert_eq!(g.battlefield.len(), 3)
                }
            }
            74095 => {
                let s = place(&mut g, &c.def, A);
                g.create_object_from_definition(
                    &named(if yes { "Fireball" } else { "Divination" }, "reveal"),
                    B,
                    H,
                );
                last_ability(&mut g, s, vec![Target::Player(B)]);
                assert_eq!(g.player(B).unwrap().hand.len(), 1);
                assert_eq!(life(&g), if yes { 19 } else { 17 });
            }
            74111 => {
                struct Order(Vec<PlayerId>);
                impl DecisionMaker for Order {
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        let choice = c
                            .candidates
                            .iter()
                            .find(|a| a.legal && g.current_has_card_type(a.id, T::Land));
                        if let Some(x) = choice {
                            if !self.0.contains(&c.player) {
                                assert!(g.player(A).unwrap().hand.is_empty());
                                self.0.push(c.player);
                            }
                            vec![x.id]
                        } else {
                            First.decide_objects(g, c)
                        }
                    }
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        c.can_accept
                    }
                }
                g = table(3);
                if yes {
                    g.turn.active_player = C;
                }
                for p in [A, B, C] {
                    filler(&mut g, p, T::Land, L);
                    for _ in 0..4 {
                        filler(&mut g, p, T::Creature, L);
                    }
                }
                let x = g.create_object_from_definition(&c.faces[1], A, Zone::Stack);
                g.push_to_stack(StackEntry::new(x, A));
                let mut dm = Order(vec![]);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(dm.0, if yes { [C, A, B] } else { [A, B, C] });
                for p in [A, B, C] {
                    assert_eq!(g.player(p).unwrap().hand.len(), 1)
                }
            }
            74113 | 74114 => {
                let s = place(&mut g, &c.def, A);
                let red = named_a(&mut g, "Raging Goblin", "red");
                let b = fighter(&mut g, B, Subtype::Wall);
                filler(&mut g, A, T::Land, H);
                filler(&mut g, A, T::Land, L);
                go(&mut g, &[s, red]);
                block(&mut g, &[(b, red)]);
                let q = harm(&mut g);
                assert_eq!(g.damage_on(red), 3);
                assert_eq!(count(&q, s), 1);
                g.move_object_by_effect(red, G).unwrap();
                targets(&mut g, q, s, 1);
                if yes {
                    named_a(&mut g, "Raging Goblin", "replacement");
                }
                resolve(&mut g, true);
                assert_eq!(g.player(A).unwrap().library.len(), usize::from(!yes))
            }
            74132 => {
                let s = place(&mut g, &c.def, A);
                let x = fighter(&mut g, A, Subtype::Cleric);
                let e = entry(&g, s, true, 1, vec![Target::Object(x)]);
                g.push_to_stack(e);
                let lose = |g: &mut GameState| {
                    change(g, x, Modification::SetSubtypes(vec![Subtype::Bear]))
                };
                if !yes {
                    lose(&mut g)
                }
                resolve(&mut g, true);
                if yes {
                    lose(&mut g)
                }
                ping(&mut g, s, x);
                assert_eq!(g.damage_on(x), u32::from(!yes));
                ping(&mut g, s, x);
                assert_eq!(g.damage_on(x), 1 + u32::from(!yes));
            }
            74177 => {
                let s = place(&mut g, &c.def, A);
                let d = CardDefinitionBuilder::new(CardId::new(), "Siege")
                    .card_types(vec![T::Battle])
                    .subtypes(vec![Subtype::Siege])
                    .defense(5)
                    .build();
                let x = place(&mut g, &d, A);
                assert!(g.set_battle_protector(x, B));
                declare(
                    &mut g,
                    &[(s, if yes { At::Battle(x) } else { At::Player(B) })],
                );
                assert_eq!(g.current_has_static_ability_id(s, K::Indestructible), yes);
                remove(&mut g, x);
                assert_eq!(g.current_has_static_ability_id(s, K::Indestructible), yes);
            }
            74210 => {
                use ironsmith::special_actions::{SpecialAction, TurnFaceUpMethod, perform};
                struct XVal(u32);
                impl DecisionMaker for XVal {
                    fn decide_number(
                        &mut self,
                        _: &GameState,
                        _: &ironsmith::decisions::context::NumberContext,
                    ) -> u32 {
                        self.0
                    }
                }
                let s = place(&mut g, &c.def, A);
                assert!(g.set_face_down(s));
                let n = if yes { 2 } else { 1 };
                fund(&mut g, if yes { "4r" } else { "2r" });
                perform(
                    SpecialAction::TurnFaceUp {
                        permanent_id: s,
                        method: TurnFaceUpMethod::TurnFaceUpAbility,
                    },
                    &mut g,
                    A,
                    &mut XVal(n),
                )
                .unwrap();
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.len(), 1 + n as usize);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| x != s && g.current_has_subtype(x, Subtype::Goblin))
                        .count(),
                    n as usize
                )
            }
            74218 => {
                if yes {
                    place(&mut g, &c.def, A);
                }
                let x = g.create_object_from_definition(&c.def, A, H);
                fund(&mut g, "r");
                assert_eq!(alt(&g, x).is_some(), yes);
                fund(&mut g, "2");
                assert!(alt(&g, x).is_some())
            }
            74222 => {
                let s = place(&mut g, &c.def, A);
                if yes {
                    let e = named_a(&mut g, "Bonesplitter", "equip");
                    attach(&mut g, e, s);
                }
                assert!(can(&g, A, s).is_none());
                let q = go(&mut g, &[s]);
                assert!(g.is_tapped(s));
                targets(&mut g, q, s, usize::from(yes));
                if yes {
                    resolve(&mut g, true);
                    assert!(
                        g.current_has_subtype(token(&g, Subtype::Dwarf), Subtype::Berserker)
                            || g.battlefield.iter().any(|&x| x != s
                                && g.current_has_subtype(x, Subtype::Dwarf)
                                && g.current_has_subtype(x, Subtype::Berserker))
                    )
                }
            }
            74238 => {
                let s = place(&mut g, &c.def, A);
                g.set_chosen_color(s, ironsmith::Color::Red);
                let x = fighter(&mut g, B, Subtype::Sliver);
                let r = named_a(&mut g, "Raging Goblin", "red");
                if yes {
                    change(&mut g, s, Modification::SetSubtypes(vec![Subtype::Bear]));
                }
                g.refresh_continuous_state().unwrap();
                ping(&mut g, r, s);
                ping(&mut g, r, x);
                assert_eq!((g.damage_on(s), g.damage_on(x)), (u32::from(yes), 0))
            }
            74246 => {
                let s = place(&mut g, &c.def, A);
                let x = place(&mut g, &c.def, A);
                if !yes {
                    remove(&mut g, x)
                }
                ready(&mut g);
                assert_eq!(ironsmith::can_attack(g.object(s).unwrap(), &g), yes);
                if yes {
                    go(&mut g, &[s, x]);
                    assert!(g.is_tapped(s) && g.is_tapped(x))
                }
            }
            74261 | 74262 => {
                g = table(3);
                let s = place(&mut g, &c.def, A);
                let x = vanilla(&mut g);
                let w = filler(&mut g, B, T::Planeswalker, F);
                let e = place(&mut g, &named("Prodigal Sorcerer", "tap"), B);
                declare(
                    &mut g,
                    &[
                        (
                            s,
                            if yes {
                                At::Planeswalker(w)
                            } else {
                                At::Player(B)
                            },
                        ),
                        (x, At::Player(C)),
                    ],
                );
                for p in [B, C] {
                    g.turn.priority_player = Some(p);
                    g.player_mut(p).unwrap().mana_pool.add(ManaSymbol::Blue, 1);
                    let t = g.create_object_from_definition(&named("Opt", "instant"), p, H);
                    assert_eq!(
                        can(&g, p, t).is_some(),
                        p == C,
                        "player {p:?}, planeswalker {yes}"
                    );
                    if p == B {
                        assert!(can(&g, p, e).is_some())
                    }
                }
            }
            74295 => {
                if yes {
                    vanilla(&mut g);
                }
                filler(&mut g, A, T::Land, L);
                fund(&mut g, "r");
                cast(&mut g, A, &c.def);
                resolve(&mut g, true);
                assert_eq!(hand(&g), 1)
            }
            74305 => {
                g = table(3);
                let s = place(&mut g, &c.def, A);
                let p = if yes { B } else { C };
                for who in [p, A] {
                    g.player_mut(who).unwrap().mana_pool.add(ManaSymbol::Red, 1);
                    cast(&mut g, who, &named("Shock", "red"));
                    if who == p {
                        extra(&mut g, s)
                    } else {
                        assert_eq!(g.stack.len(), 1)
                    }
                    g.stack.pop();
                }
                assert_eq!(g.player(A).unwrap().life, 42)
            }
            74319 => {
                let s = place(&mut g, &c.def, A);
                let x = if yes { s } else { vanilla(&mut g) };
                g.move_object_by_effect(x, H).unwrap();
                queue(&mut g, s, 1);
                resolve(&mut g, true);
                assert_eq!(hand(&g), 0);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1)
            }
            74335 => {
                let x = g.create_object_from_definition(
                    &named(
                        if yes {
                            "Raging Goblin"
                        } else {
                            "Elvish Visionary"
                        },
                        "return",
                    ),
                    A,
                    G,
                );
                let s = enter(&mut g, &c.def);
                aimed(&mut g, s, x);
                resolve(&mut g, true);
                assert_eq!(hand(&g), 1);
                assert_eq!(g.current_has_static_ability_id(s, K::Haste), yes);
            }
            _ => unreachable!(),
        }
    }
}
