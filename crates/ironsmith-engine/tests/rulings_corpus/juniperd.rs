//! Fourth Juniper section. Inspect payment, trigger and zone outcomes on the named cards.
use super::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    CombatState, DecisionMaker, Effect, ManaCost, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    resolution::ResolutionProgram as Program,
};
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const ST: Zone = Zone::Stack;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn body(n: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(n, n))
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&body(2).build(), p, BF)
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    refresh(g);
}
fn hide(g: &mut GameState, id: ObjectId) {
    change(g, id, Modification::AddAbility(StaticAbility::shroud()));
}
fn invalid(g: &GameState) -> bool {
    validate_stack_entry_targets(g, g.stack.last().unwrap())
        .unwrap()
        .2
}
fn program(g: &GameState, s: ObjectId, i: usize) -> (StackEntry, Program) {
    let o = g.object(s).unwrap();
    if o.zone == ST {
        return (
            StackEntry::new(s, A),
            o.spell_effect.as_deref().unwrap().clone(),
        );
    }
    let mut choices = o
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(j, a)| match &a.kind {
            AbilityKind::Triggered(t) => Some((j, t.effects.clone())),
            AbilityKind::Activated(t) => Some((j, t.effects.clone())),
            _ => None,
        });
    let (j, p) = if i == usize::MAX {
        choices.last()
    } else {
        choices.nth(i)
    }
    .expect("ability");
    (
        StackEntry::ability(s, A, p.clone())
            .with_source_info(o.stable_id, o.name.to_string())
            .with_ability_index(j),
        p,
    )
}
fn announce(g: &mut GameState, s: ObjectId, i: usize, ts: Vec<Target>) {
    refresh(g);
    let (mut e, p) = program(g, s, i);
    let r = reqs(g, &p, A, Some(s), None);
    for t in &ts {
        assert!(
            r.iter().any(|q| q.legal_targets.contains(t)),
            "missing legal target {t:?}"
        );
    }
    e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e);
    assert!(!invalid(g), "legal initially");
}
use ironsmith::{
    LegalAction, compute_legal_actions,
    decisions::context::{NumberContext, SelectObjectsContext},
    game_loop::execute_combat_damage_step,
};
struct Choice {
    ts: Vec<Target>,
    yes: bool,
    x: u32,
}
impl DecisionMaker for Choice {
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        self.ts.clone()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.yes && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(if self.yes {
                c.max.unwrap_or(c.candidates.len())
            } else {
                c.min
            })
            .map(|o| o.id)
            .collect()
    }
}
fn pop_as(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(
        g,
        &mut Choice {
            ts: vec![],
            yes,
            x: 4,
        },
    )
    .unwrap()
    .expect_complete();
    refresh(g);
}
fn pop(g: &mut GameState) {
    pop_as(g, true)
}
fn pending(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn damage(g: &mut GameState, s: ObjectId, attacker: ObjectId) {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: attacker,
        target: AttackTarget::Player(B),
    });
    execute_combat_damage_step(g, &t, false);
    let mut q = pending(g, s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choice {
            ts: vec![],
            yes: true,
            x: 0,
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn stock(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&body(1).build(), p, Zone::Library);
    }
}
fn attack(g: &mut GameState, ds: &[(ObjectId, At)]) -> TriggerQueue {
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
    apply_blocker_declarations(g, &mut combat, &mut q, &ds, B).unwrap();
    g.combat = Some(combat);
    q
}
use super::myriad::{act, fund};
use ironsmith::{
    AttackTarget as At, AttackerDeclaration, ChooseSpec, ObjectKind, Supertype,
    decision::BlockerDeclaration,
    game_loop::{
        apply_attacker_declarations_with_dm, apply_blocker_declarations,
        generate_and_queue_step_triggers,
    },
};
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    for x in g.battlefield.clone() {
        g.remove_summoning_sickness(x);
    }
    refresh(g);
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    let s = g.create_object_from_definition(&c.def, A, BF);
    refresh(g);
    s
}
fn named(route: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[n]})).remove(0)
}
fn step(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.phase = if step == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(step);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, n: usize, ts: Vec<Target>) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choice {
            ts,
            yes: true,
            x: 2,
        },
    )
    .unwrap();
}
fn offer(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}
fn activations(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
        .collect()
}
fn effect(g: &mut GameState, id: ObjectId, p: PlayerId, e: Effect) {
    g.push_to_stack(StackEntry::ability(id, p, vec![e]));
    pop(g);
}
use Zone::{Hand as H, Library as L};
use ironsmith::{
    Ability, ColorSet, continuous::PtSublayer, decisions::context::SelectOptionsContext,
    events::SpellCastEvent, object::AttachmentTarget, triggers::TriggerEvent,
};
const C: PlayerId = PlayerId(2);
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn = game().turn;
    g
}
fn move_to(g: &mut GameState, x: ObjectId, z: Zone) -> ObjectId {
    g.move_object_by_effect(x, z).unwrap()
}
fn arrive(g: &mut GameState, c: &Case) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, H);
    move_to(g, x, BF)
}
fn trigger(g: &mut GameState, s: ObjectId, ts: Vec<Target>) {
    let q = pending(g, s);
    stack(g, q, s, 1, ts)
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
    )
}
fn cast(g: &mut GameState, x: ObjectId) {
    let a = offer(g, x).unwrap();
    act(g, A, a, &mut First).unwrap()
}
fn phase(g: &mut GameState, p: Phase, t: Step) -> TriggerQueue {
    g.turn.phase = p;
    g.turn.step = Some(t);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn all(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn hit(g: &mut GameState, s: ObjectId, x: ObjectId) {
    effect(g, s, A, Effect::deal_damage(1, Obj(x)))
}
fn typ(t: CardType) -> CardDefinition {
    body(1).card_types(vec![t]).build()
}
use ChooseSpec::{SpecificObject as Obj, SpecificPlayer as Pl};
fn pref(ts: Vec<Target>) -> Choice {
    Choice {
        yes: true,
        x: 1,
        ts,
    }
}
fn caster(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, p, ST);
    g.push_to_stack(StackEntry::new(x, p));
    let ev = TriggerEvent::new(
        SpellCastEvent::from_completed_cast(x, p, H, g),
        Default::default(),
    );
    g.queue_trigger_event(ev.provenance(), ev);
    x
}
fn sub(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    g.create_object_from_definition(&body(2).subtypes(vec![t]).build(), p, BF)
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g)
}
fn single(g: &mut GameState, s: ObjectId, i: usize, ts: Vec<Target>) {
    announce(g, s, i, ts);
    pop(g)
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("unstable state")
}
fn early(c: &Case) {
    let mut g = game();
    match c.id {
        37304 => {
            for respond in [false, true] {
                let mut g = game();
                let s = put(&mut g, c);
                let x = g.create_object_from_definition(
                    &named("llanowar-elves", "Llanowar Elves"),
                    A,
                    BF,
                );
                let y = move_to(&mut g, x, GY);
                all(&mut g);
                assert_eq!(g.stack.len(), 1);
                if respond {
                    move_to(&mut g, y, H);
                }
                pop(&mut g);
                assert_eq!(g.exile.len(), usize::from(!respond));
                single(&mut g, s, 2, vec![]);
                assert_eq!(
                    g.current_abilities(s)
                        .unwrap()
                        .iter()
                        .filter(|a| matches!(a.kind, AbilityKind::Activated(_)))
                        .count(),
                    if respond { 1 } else { 2 }
                );
            }
        }
        37332 => {
            let x = g.create_object_from_definition(&c.def, A, H);
            fund(&mut g, "3br");
            let dash=compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:ironsmith::CastingMethod::Alternative(_),..}if *spell_id==x)).expect("dash");
            act(&mut g, A, dash, &mut First).unwrap();
            pop(&mut g);
            let s = g.battlefield[0];
            let y = unit(&mut g, B);
            super::prepare::copy_as(&mut g, y, s);
            assert!(g.object_has_ability(s, &StaticAbility::haste()));
            assert!(!g.object_has_ability(y, &StaticAbility::haste()));
            let mut q = phase(&mut g, Phase::Ending, Step::End);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            pop(&mut g);
            assert!(g.battlefield.contains(&y));
            assert!(!g.battlefield.contains(&s));
        }
        37345 => {
            struct Archer;
            impl DecisionMaker for Archer {
                fn decide_text(
                    &mut self,
                    _: &GameState,
                    c: &ironsmith::decisions::context::TextInputContext,
                ) -> String {
                    if let Some(names) = &c.allowed_names {
                        assert!(!names.iter().any(|n| n == "Artifact" || n == "Snow"));
                        assert!(names.iter().any(|n| n == "Archer"))
                    }
                    "Archer".into()
                }
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c.options.iter().find(|o| o.description == "Archer") {
                        assert!(
                            !c.options.iter().any(|o| o.legal
                                && (o.description == "Artifact" || o.description == "Snow"))
                        );
                        return vec![o.index];
                    }
                    First.decide_options(g, c)
                }
            }
            let x = g.create_object_from_definition(&c.faces[1], A, ST);
            let k = g.object(x).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(x, A));
            resolve_stack_entry_with(&mut g, &mut Archer)
                .unwrap()
                .expect_complete();
            let y = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.chosen_creature_type(y), Some(Subtype::Archer))
        }
        37346 => {
            let s = g.create_object_from_definition(&c.faces[1], A, BF);
            assert!(g.chosen_creature_type(s).is_none());
            let j = g
                .current_abilities(s)
                .unwrap()
                .iter()
                .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
                .unwrap();
            ironsmith::special_actions::perform_activate_mana_ability(&mut g, A, s, j, &mut First)
                .unwrap();
            let x = g.create_object_from_definition(&body(1).build(), A, H);
            let y = g.create_object_from_definition(
                &body(1).supertypes(vec![Supertype::Legendary]).build(),
                A,
                H,
            );
            assert!(offer(&g, x).is_none());
            cast(&mut g, y);
            assert_eq!(g.players[0].mana_pool.total(), 0)
        }
        37356 | 37358 => {
            let s = put(&mut g, c);
            let d = if c.id == 37356 {
                named("bonesplitter", "Bonesplitter")
            } else {
                named("llanowar-elves", "Llanowar Elves")
            };
            let x = g.create_object_from_definition(&d, A, BF);
            g.remove_summoning_sickness(x);
            fund(&mut g, "1");
            let mana_offered = |g: &GameState| {
                compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
            };
            if c.id == 37358 {
                assert!(mana_offered(&g));
            }
            let (mut e, p) = program(&g, s, 1);
            let r = reqs(&g, &p, A, Some(s), Some(&[0]));
            e.chosen_modes = Some(vec![0]);
            e.targets = vec![O(x)];
            e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
            g.push_to_stack(e);
            pop(&mut g);
            assert!(g.is_tapped(x));
            g.untap(x);
            refresh(&mut g);
            assert!(!g.can_activate_abilities_of(x));
            if c.id == 37356 {
                assert!(activations(&g, x).is_empty())
            } else {
                // The low-level executor assumes an already legal action.
                assert!(!mana_offered(&g));
            }
        }
        37395 => {
            let s = g.create_object_from_definition(&c.def, B, BF);
            let x = g.create_object_from_definition(
                &named("prodigal-sorcerer", "Prodigal Sorcerer"),
                A,
                BF,
            );
            g.remove_summoning_sickness(x);
            refresh(&mut g);
            fund(&mut g, "2");
            let a = activations(&g, x).remove(0);
            act(&mut g, A, a, &mut pref(vec![O(s)])).unwrap();
            assert_eq!(g.players[0].mana_pool.total(), 0);
            pop(&mut g);
            assert_eq!(g.damage_on(s), 1)
        }
        37396 => {
            let s = g.create_object_from_definition(&c.def, B, BF);
            let x = g.create_object_from_definition(&named("man-o-war", "Man-o'-War"), A, H);
            let y = move_to(&mut g, x, BF);
            trigger(&mut g, y, vec![O(s)]);
            pop(&mut g);
            assert_eq!(g.players[1].hand.len(), 1);
            assert_eq!(g.players[0].mana_pool.total(), 0)
        }
        37420 | 37421 => {
            for mask in 0..if c.id == 37420 { 4 } else { 1 } {
                let mut g = game();
                let x =
                    g.create_object_from_definition(&named("bonesplitter", "Bonesplitter"), A, BF);
                let s = arrive(&mut g, c);
                trigger(&mut g, s, vec![O(x), O(s)]);
                if mask & 1 != 0 {
                    hide(&mut g, s)
                }
                if mask & 2 != 0 {
                    hide(&mut g, x)
                }
                assert_eq!(invalid(&g), mask == 3);
                pop(&mut g);
                assert_eq!(
                    g.object(x).unwrap().attached_to,
                    if mask == 0 {
                        Some(AttachmentTarget::Object(s))
                    } else {
                        None
                    }
                );
            }
        }
        37431 => {
            let s = put(&mut g, c);
            stock(&mut g, A, 1);
            let x = unit(&mut g, B);
            let y = g.create_object_from_definition(&named("pacifism", "Pacifism"), A, H);
            fund(&mut g, "1w");
            let a = offer(&g, y).unwrap();
            act(&mut g, A, a, &mut pref(vec![O(x)])).unwrap();
            assert_eq!(g.stack.last().unwrap().object_id, s);
            pop(&mut g);
            assert_eq!(g.players[0].hand.len(), 1)
        }
        37437 => {
            let d = named("swamp", "Swamp");
            let xs = [A, B].map(|p| g.create_object_from_definition(&d, p, BF));
            put(&mut g, c);
            for x in xs {
                assert!(g.current_is_creature(x));
                assert!(g.current_has_card_type(x, Land));
                assert_eq!(g.current_colors(x), Some(ColorSet::BLACK));
                assert_eq!(g.calculated_power(x), Some(1));
            }
        }
        37448 => {
            let s = put(&mut g, c);
            let q = attack(&mut g, &[(s, At::Player(B))]);
            stack(&mut g, q, s, 1, vec![]);
            pop(&mut g);
            assert!(g.battlefield.contains(&s));
            assert_eq!(g.counter_count(s, PLUS), 0);
            assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 1)
        }
        37450..=37452 => {
            let types = [Artifact, Battle, Creature, Enchantment, Land, Planeswalker];
            for t in types {
                let x = g.create_object_from_definition(
                    &body(2)
                        .card_types(vec![t])
                        .supertypes(vec![Supertype::Snow])
                        .build(),
                    A,
                    BF,
                );
                effect(&mut g, x, A, Effect::sacrifice_source())
            }
            let s = g.create_object_from_definition(&c.def, A, H);
            fund(&mut g, "br");
            assert!(offer(&g, s).is_none());
            fund(&mut g, "g");
            cast(&mut g, s);
            assert_eq!(g.players[0].mana_pool.total(), 0);
            let x = g.stack.last().unwrap().object_id;
            assert_eq!(
                g.object(x).unwrap().mana_cost_owned().unwrap().mana_value(),
                8
            );
            pop(&mut g);
            if c.id == 37452 {
                let x = g.battlefield[0];
                stock(&mut g, A, 8);
                damage(&mut g, x, x);
                pop(&mut g);
                assert_eq!(g.counter_count(x, PLUS), 6);
                assert_eq!(g.players[0].hand.len(), 6)
            }
        }
        37458 => {
            let s = put(&mut g, c);
            let d = named("mountain", "Mountain");
            let x = g.create_object_from_definition(&d, A, BF);
            let n = activations(&g, x).len();
            single(&mut g, s, 2, vec![]);
            move_to(&mut g, s, GY);
            let y = g.create_object_from_definition(&d, A, BF);
            refresh(&mut g);
            for z in [x, y] {
                assert_eq!(activations(&g, z).len(), n + 1)
            }
            change(&mut g, y, Modification::ChangeController(B));
            assert_eq!(activations(&g, y).len(), 0)
        }
        37461 => {
            let s = put(&mut g, c);
            let t = unit(&mut g, A);
            let x = g.create_object_from_definition(&named("plains", "Plains"), A, H);
            move_to(&mut g, x, BF);
            let q = pending(&mut g, s);
            stack(&mut g, q, s, 2, vec![O(t)]);
            pop(&mut g);
            pop(&mut g);
            assert_eq!(g.players[0].life, 21);
            assert_eq!(g.counter_count(t, PLUS), 1)
        }
        37462 => {
            let s = put(&mut g, c);
            single(&mut g, s, 2, vec![]);
            let t = g.create_object_from_definition(
                &body(6).protection_from(ColorSet::RED).build(),
                B,
                BF,
            );
            let x = g.create_object_from_definition(&named("mountain", "Mountain"), A, H);
            move_to(&mut g, x, BF);
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut pref(vec![O(t)])).unwrap();
            assert_eq!(g.stack.last().unwrap().targets, vec![O(t)]);
            pop(&mut g);
            assert_eq!(g.damage_on(t), 4)
        }
        37463 | 37464 => {
            let s = put(&mut g, c);
            stock(&mut g, A, 2);
            for p in [A, B] {
                let x = unit(&mut g, B);
                change(&mut g, x, Modification::ChangeController(p));
                move_to(&mut g, x, GY);
                trigger(&mut g, s, vec![]);
                pop_as(&mut g, false)
            }
            assert_eq!(g.players[0].life, 18);
            assert_eq!(g.players[0].hand.len(), 2)
        }
        _ => unreachable!(),
    }
}
fn mid(c: &Case) {
    let mut g = game();
    match c.id {
        37469 | 37471 => {
            let x = unit(&mut g, B);
            let y = move_to(&mut g, x, GY);
            g.create_object_from_definition(&body(2).build(), B, H);
            let s = arrive(&mut g, c);
            trigger(&mut g, s, vec![O(y)]);
            pop(&mut g);
            let ids = g.exile.iter().copied().collect::<Vec<_>>();
            assert_eq!(ids.len(), 2);
            fund(&mut g, "3");
            assert!(
                ids.iter().all(|&i| offer(&g, i).is_some()),
                "exiled choices {:?}",
                ids.iter()
                    .map(|&i| (g.current_name(i), offer(&g, i).is_some()))
                    .collect::<Vec<_>>()
            );
            if c.id == 37469 {
                change(&mut g, s, Modification::ChangeController(B));
                assert!(ids.iter().all(|&i| offer(&g, i).is_none()));
                change(&mut g, s, Modification::ChangeController(A));
                assert!(ids.iter().all(|&i| offer(&g, i).is_none()))
            } else {
                cast(&mut g, ids[0]);
                pop(&mut g);
                assert_eq!(g.exile.len(), 1);
                assert!(offer(&g, ids[1]).is_none())
            }
        }
        37473 => {
            for pay in [false, true] {
                let mut g = game();
                let t = unit(&mut g, B);
                let s = arrive(&mut g, c);
                trigger(&mut g, s, vec![O(t)]);
                pop(&mut g);
                assert_eq!(g.exile.len(), 1);
                move_to(&mut g, s, GY);
                let mut q = phase(&mut g, Phase::Ending, Step::End);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                if pay {
                    fund(&mut g, "3b")
                }
                pop_as(&mut g, pay);
                assert_eq!(g.exile.len(), usize::from(pay));
                assert_eq!(g.battlefield.len(), usize::from(!pay))
            }
        }
        37480 => {
            let s = g.create_object_from_definition(&c.def, A, GY);
            let t = g.create_object_from_definition(&body(7).build(), B, BF);
            let x = caster(
                &mut g,
                A,
                &body(7)
                    .subtypes(vec![Subtype::Eldrazi])
                    .mana_cost(ManaCost::from_generic(7))
                    .build(),
            );
            trigger(&mut g, s, vec![]);
            assert!(g.stack.last().unwrap().is_ability);
            pop(&mut g);
            assert_eq!(g.damage_on(t), 5);
            assert_eq!(g.exile.len(), 1);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, x)
        }
        37506 => {
            stock(&mut g, A, 4);
            g.create_object_from_definition(&body(1).build(), B, H);
            let x = caster(&mut g, A, &c.def);
            trigger(&mut g, x, vec![P(B)]);
            pop(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
            assert!(g.players[1].hand.is_empty());
            assert_eq!(g.battlefield.len(), 1);
            assert!(g.is_face_down(g.battlefield[0]))
        }
        37514 => {
            for n in [5, 6, 7] {
                let mut g = game();
                stock(&mut g, A, 4);
                for _ in 0..n {
                    g.create_object_from_definition(&body(1).build(), A, H);
                }
                let s = g.create_object_from_definition(&c.def, A, H);
                fund(&mut g, "91");
                cast(&mut g, s);
                assert_eq!(g.stack.len(), 1 + usize::from(n < 7));
                if n < 7 {
                    pop(&mut g)
                }
                assert_eq!(g.players[0].hand.len(), 7)
            }
        }
        37515 => {
            let s = put(&mut g, c);
            let d = named("sheer-drop", "Sheer Drop");
            let victim = unit(&mut g, B);
            g.tap(victim);
            let land = g.create_object_from_definition(&typ(Land), A, BF);
            let id = g.create_object_from_definition(&d, A, H);
            fund(&mut g, "5w");
            let awaken=compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:ironsmith::CastingMethod::Alternative(_),..}if *spell_id==id)).expect("awaken");
            act(&mut g, A, awaken, &mut pref(vec![O(victim), O(land)])).unwrap();
            assert_eq!(g.players[0].mana_pool.total(), 0);
            let x = g.stack.last().unwrap().object_id;
            g.create_object_from_definition(
                &body(1).mana_cost(ManaCost::from_generic(3)).build(),
                A,
                H,
            );
            let a = activations(&g, s).remove(0);
            act(
                &mut g,
                A,
                a,
                &mut Choice {
                    ts: vec![O(x)],
                    x: 3,
                    yes: true,
                },
            )
            .unwrap();
            pop(&mut g);
            assert_eq!(g.players[0].hand.len(), 0);
            assert_eq!(g.players[0].graveyard.len(), 2)
        }
        37523 => {
            let s = put(&mut g, c);
            for p in [A, B] {
                caster(&mut g, p, &body(1).color_indicator(ColorSet::BLUE).build());
                trigger(&mut g, s, vec![]);
                pop(&mut g);
                pop(&mut g)
            }
            assert_eq!(g.players[0].life, 22)
        }
        37530 => {
            put(&mut g, c);
            let m = g.create_object_from_definition(
                &named("moonring-mirror", "Moonring Mirror"),
                A,
                BF,
            );
            stock(&mut g, A, 5);
            effect(&mut g, m, A, Effect::draw(1));
            let q = pending(&mut g, m);
            stack(&mut g, q, m, 2, vec![]);
            pop(&mut g);
            pop(&mut g);
            assert_eq!(g.exile.len(), 2);
            g.next_turn();
            g.next_turn();
            let q = step(&mut g, A, Step::Upkeep);
            stack(&mut g, q, m, 1, vec![]);
            pop(&mut g);
            assert_eq!(g.players[0].hand.len(), 2);
            assert_eq!(g.exile.len(), 1)
        }
        37533 => {
            use ironsmith_core::CoinFace::{Heads, Tails};
            put(&mut g, c);
            let x = g.create_object_from_definition(&named("mana-clash", "Mana Clash"), A, ST);
            announce(&mut g, x, 0, vec![P(B)]);
            for f in [Heads, Tails, Tails, Heads, Heads, Heads] {
                g.force_next_coin_flip(f)
            }
            struct Keep(bool);
            impl DecisionMaker for Keep {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c
                        .options
                        .iter()
                        .find(|o| o.description.contains("Keep Heads"))
                    {
                        if !self.0 {
                            assert!(c.description.contains("Bob: Tails"), "{}", c.description);
                            self.0 = true
                        }
                        return vec![o.index];
                    }
                    First.decide_options(g, c)
                }
            }
            let mut dm = Keep(false);
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert!(dm.0);
            assert_eq!(g.players[1].life, 19);
            assert_eq!(g.players[0].life, 20)
        }
        37562 => {
            for _ in 0..3 {
                g.create_object_from_definition(&body(1).build(), A, GY);
            }
            let s = arrive(&mut g, c);
            trigger(&mut g, s, vec![]);
            let n = g.calculated_power(s).unwrap();
            pop(&mut g);
            assert_eq!(g.calculated_power(s), Some(n + 3));
            assert_eq!(g.damage_on(s), 0)
        }
        37588 => {
            let xs = [A, B].map(|p| g.create_object_from_definition(&typ(Land), p, BF));
            for x in xs {
                hide(&mut g, x)
            }
            let s = arrive(&mut g, c);
            trigger(&mut g, s, vec![]);
            assert!(g.stack.last().unwrap().targets.is_empty());
            pop(&mut g);
            for x in xs {
                assert!(!g.battlefield.contains(&x))
            }
        }
        37590 => {
            let s = put(&mut g, c);
            sub(&mut g, A, Subtype::Goblin);
            sub(&mut g, B, Subtype::Goblin);
            single(&mut g, s, 0, vec![]);
            assert_eq!(tokens(&g).len(), 2);
            single(&mut g, s, 0, vec![]);
            assert_eq!(tokens(&g).len(), 6)
        }
        37592 => {
            let s = put(&mut g, c);
            let q = attack(&mut g, &[(s, At::Player(B))]);
            stack(&mut g, q, s, 1, vec![]);
            pop(&mut g);
            assert_eq!(tokens(&g).len(), 2);
            for t in tokens(&g) {
                change(&mut g, t, Modification::AddAbility(StaticAbility::haste()));
                assert!(
                    ironsmith::combat_state::get_attack_target(g.combat.as_ref().unwrap(), t)
                        .is_none()
                )
            }
        }
        37600 => {
            for n in 0..3 {
                let mut g = game();
                let s = put(&mut g, c);
                let t = unit(&mut g, B);
                let a = g.create_object_from_definition(
                    &named("holy-strength", "Holy Strength"),
                    A,
                    BF,
                );
                if n != 0 {
                    attach(&mut g, a, s)
                }
                let q = attack(&mut g, &[(s, At::Player(B))]);
                stack(&mut g, q, s, usize::from(n != 0), vec![O(t)]);
                if n == 1 {
                    move_to(&mut g, a, GY);
                }
                if n != 0 {
                    pop(&mut g)
                }
                assert_eq!(g.battlefield.contains(&t), n != 2)
            }
        }
        37629 => {
            let x = unit(&mut g, A);
            let y = unit(&mut g, B);
            stock(&mut g, A, 3);
            let s = g.create_object_from_definition(&c.def, A, ST);
            announce(&mut g, s, 0, vec![O(x)]);
            pop(&mut g);
            all(&mut g);
            pop(&mut g);
            let a = *g.battlefield.iter().find(|&&i| i != x && i != y).unwrap();
            attach(&mut g, a, y);
            all(&mut g);
            assert!(g.stack.is_empty());
            g.next_turn();
            let mut q = step(&mut g, B, Step::Upkeep);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack.len(), 1);
            pop(&mut g);
            assert_eq!(g.players[0].hand.len(), 1)
        }
        37636 => {
            for wall in [false, true] {
                let mut g = game();
                let x = unit(&mut g, A);
                let s = put(&mut g, c);
                attach(&mut g, s, x);
                sba(&mut g);
                assert!(g.battlefield.contains(&s));
                change(
                    &mut g,
                    x,
                    if wall {
                        Modification::AddSubtypes(vec![Subtype::Wall])
                    } else {
                        Modification::ChangeController(B)
                    },
                );
                sba(&mut g);
                assert!(!g.battlefield.contains(&s));
                assert_eq!(g.players[0].graveyard.len(), 1)
            }
        }
        37642 => {
            let s = put(&mut g, c);
            let x = g.create_object_from_definition(
                &named("apothecary-white", "Apothecary White"),
                A,
                BF,
            );
            g.remove_summoning_sickness(x);
            fund(&mut g, "w");
            let a = activations(&g, x).remove(0);
            act(&mut g, A, a, &mut pref(vec![])).unwrap();
            assert!(g.is_tapped(s));
            pop(&mut g);
            assert_eq!(tokens(&g).len(), 1)
        }
        37656 => {
            for d in &c.faces {
                g.register_linked_face_definition(d)
            }
            let s = put(&mut g, c);
            let x = sub(&mut g, A, Subtype::Werewolf);
            let y = unit(&mut g, B);
            attack(&mut g, &[(x, At::Player(B))]);
            block(&mut g, &[(y, x)]);
            effect(&mut g, s, A, Effect::transform(ChooseSpec::Source));
            assert!(g.object_has_ability(x, &StaticAbility::menace()));
            assert!(ironsmith::combat_state::is_blocked(
                g.combat.as_ref().unwrap(),
                x
            ))
        }
        37683..=37685 => {
            let x = g.create_object_from_definition(&typ(Land), B, BF);
            let y = g.create_object_from_definition(&typ(Land), A, BF);
            let s = put(&mut g, c);
            attach(&mut g, s, x);
            if c.id == 37684 {
                move_to(&mut g, x, GY);
                sba(&mut g);
                assert_eq!(g.players[0].graveyard.len(), 1);
                assert!(g.object(y).unwrap().attached_to.is_none())
            } else {
                if c.id == 37685 {
                    hide(&mut g, y)
                }
                effect(&mut g, x, B, Effect::tap(Obj(x)));
                trigger(&mut g, s, vec![]);
                assert!(g.stack[0].targets.is_empty());
                pop(&mut g);
                assert!(!g.battlefield.contains(&x));
                assert_eq!(
                    g.object(s).unwrap().attached_to,
                    Some(AttachmentTarget::Object(y))
                )
            }
        }
        _ => unreachable!(),
    }
}
fn late(c: &Case) {
    let mut g = game();
    match c.id {
        37690 => {
            struct Order(bool, Vec<PlayerId>);
            impl DecisionMaker for Order {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    let opts = c.options.iter().filter(|o| o.legal).collect::<Vec<_>>();
                    if opts.len() == 2 {
                        self.1.push(c.player);
                        return vec![opts[self.0 as usize].index];
                    }
                    First.decide_options(g, c)
                }
            }
            let mut outcomes = vec![];
            for second in [false, true] {
                let mut g = game();
                let s = g.create_object_from_definition(&c.faces[1], A, BF);
                let x = sub(&mut g, A, Subtype::Wizard);
                let y = g.create_object_from_definition(&body(7).build(), B, BF);
                effect(
                    &mut g,
                    s,
                    A,
                    Effect::prevent_damage(1, Obj(y), Until::EndOfTurn),
                );
                let mut dm = Order(second, vec![]);
                g.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![Effect::deal_damage(2, Obj(y))],
                ));
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(dm.1, [B]);
                outcomes.push(g.damage_on(y))
            }
            outcomes.sort();
            assert_eq!(outcomes, [2, 3])
        }
        37691 => {
            g.create_object_from_definition(&c.faces[1], A, BF);
            let x = g.create_object_from_definition(
                &body(4)
                    .subtypes(vec![Subtype::Wizard])
                    .with_ability(Ability::static_ability(StaticAbility::trample()))
                    .build(),
                A,
                BF,
            );
            let y = unit(&mut g, B);
            attack(&mut g, &[(x, At::Player(B))]);
            block(&mut g, &[(y, x)]);
            let combat = g.combat.clone().unwrap();
            execute_combat_damage_step(&mut g, &combat, false);
            assert_eq!(g.damage_on(y), 4);
            assert_eq!(g.players[1].life, 16)
        }
        37696 => {
            g.create_object_from_definition(&c.faces[1], A, BF);
            let x = sub(&mut g, A, Subtype::Wizard);
            change(
                &mut g,
                x,
                Modification::AddAbility(StaticAbility::lifelink()),
            );
            effect(&mut g, x, A, Effect::deal_damage(2, Pl(B)));
            assert_eq!(g.players[1].life, 16);
            assert_eq!(g.players[0].life, 24)
        }
        37702 => {
            for take in [false, true] {
                let mut g = game();
                let s = arrive(&mut g, c);
                let mut q = pending(&mut g, s);
                assert_eq!(q.entries.len(), 1);
                struct Plan(bool);
                impl DecisionMaker for Plan {
                    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                        vec![P(B)]
                    }
                    fn decide_distribute(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::DistributeContext,
                    ) -> Vec<(Target, u32)> {
                        vec![(P(B), c.total)]
                    }
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        self.0 && c.can_accept
                    }
                    fn decide_objects(
                        &mut self,
                        g: &GameState,
                        c: &SelectObjectsContext,
                    ) -> Vec<ObjectId> {
                        if self.0 {
                            First.decide_objects(g, c)
                        } else {
                            vec![]
                        }
                    }
                }
                let mut dm = Plan(take);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                let x = g.create_object_from_definition(&typ(Artifact), A, BF);
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.battlefield.contains(&x), !take);
                assert_eq!(g.players[1].life, if take { 16 } else { 20 });
            }
        }
        37734..=37736 => {
            for d in &c.faces {
                g.register_linked_face_definition(d)
            }
            let xs = [A, A, B].map(|p| unit(&mut g, p));
            for x in &xs[..2] {
                move_to(&mut g, *x, GY);
            }
            if c.id != 37734 {
                move_to(&mut g, xs[2], GY);
            }
            let s = put(&mut g, c);
            assert!(g.current_has_supertype(s, Supertype::Legendary));
            let q = phase(&mut g, Phase::Ending, Step::End);
            stack(&mut g, q, s, usize::from(c.id != 37734), vec![]);
            if c.id == 37734 {
                move_to(&mut g, xs[2], GY);
                assert!(pending(&mut g, s).entries.is_empty());
                assert!(!g.is_flipped(s))
            } else {
                pop(&mut g);
                assert!(g.is_flipped(s));
                assert!(g.current_has_supertype(s, Supertype::Legendary));
                assert!(g.current_has_card_type(s, Enchantment))
            }
        }
        37740 => {
            let s = put(&mut g, c);
            g.add_counters(s, PLUS, 3).unwrap();
            let x = unit(&mut g, A);
            g.add_counters(x, PLUS, 1).unwrap();
            single(&mut g, s, 0, vec![O(x)]);
            g.remove_counters(x, PLUS, 1, None, None).unwrap();
            assert_eq!(g.counter_count(x, PLUS), 0);
            let f = unit(&mut g, B);
            hit(&mut g, f, x);
            hit(&mut g, f, x);
            assert_eq!(g.damage_on(x), 0);
            hit(&mut g, f, s);
            assert_eq!(g.damage_on(s), 1)
        }
        37742 | 37743 => {
            let s = put(&mut g, c);
            let x = g.create_object_from_definition(&named("mind-stone", "Mind Stone"), A, BF);
            fund(&mut g, "r");
            stock(&mut g, A, 3);
            let a = compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
                .unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            assert!(g.stack.is_empty());
            assert!(pending(&mut g, s).entries.is_empty());
            g.untap(x);
            let a = activations(&g, x).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack.last().unwrap().object_id, s);
            pop(&mut g);
            assert_eq!(g.stack.len(), 2);
            pop(&mut g);
            pop(&mut g);
            assert_eq!(g.players[0].hand.len(), 2)
        }
        37774 => {
            let s = put(&mut g, c);
            let x = unit(&mut g, A);
            let y = unit(&mut g, A);
            g.add_counters(x, PLUS, 2).unwrap();
            set(&mut g, y, 3);
            stock(&mut g, A, 10);
            let q = attack(&mut g, &[(s, At::Player(B))]);
            stack(&mut g, q, s, 1, vec![]);
            pop(&mut g);
            assert_eq!(g.players[0].graveyard.len(), 2);
            assert_eq!(g.exile.len(), 7);
            assert_eq!(g.players[0].library.len(), 3)
        }
        37778 | 37779 => {
            let s = put(&mut g, c);
            g.create_object_from_definition(&body(1).build(), B, H);
            caster(&mut g, A, &body(2).subtypes(vec![Subtype::Spirit]).build());
            trigger(&mut g, s, vec![P(B)]);
            pop(&mut g);
            assert!(g.players[1].hand.is_empty());
            assert_eq!(g.exile.len(), 1);
            let x = *g.exile.iter().next().unwrap();
            assert!(!g.is_face_down(x));
            move_to(&mut g, s, GY);
            all(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert!(g.exile.contains(&x))
        }
        37780 => {
            let watch =
                g.create_object_from_definition(&named("sigil-captain", "Sigil Captain"), A, BF);
            let s = arrive(&mut g, c);
            trigger(&mut g, s, vec![]);
            pop(&mut g);
            let t = tokens(&g)[0];
            assert_eq!(g.calculated_power(t), Some(2));
            assert_eq!(g.calculated_toughness(t), Some(1));
            assert_eq!(pending(&mut g, watch).entries.len(), 1)
        }
        37781 => {
            for n in [0, 3] {
                let mut g = game();
                let d = named("forest", "Forest");
                for _ in 0..5 {
                    g.create_object_from_definition(&d, A, L);
                }
                let s = arrive(&mut g, c);
                trigger(&mut g, s, vec![]);
                if n == 0 {
                    move_to(&mut g, s, GY);
                } else {
                    for _ in 1..n {
                        g.create_object_from_definition(
                            &body(1)
                                .card_types(vec![Enchantment])
                                .subtypes(vec![Subtype::Shrine])
                                .build(),
                            A,
                            BF,
                        );
                    }
                }
                let before = g.irreversible_random_count();
                pop(&mut g);
                assert_eq!(g.players[0].library.len(), 5 - n);
                assert!(g.irreversible_random_count() > before);
                assert_eq!(g.battlefield.iter().filter(|&&i| g.is_tapped(i)).count(), n)
            }
        }
        37795 => {
            let mut g = three();
            let s = g.create_object_from_definition(&c.faces[1], A, BF);
            g.add_counters(s, CounterType::Loyalty, 4).unwrap();
            let x = unit(&mut g, B);
            single(&mut g, s, 0, vec![O(x)]);
            g.set_current_controller(x, C).unwrap();
            g.next_turn();
            g.next_turn();
            assert_eq!(g.turn.active_player, C);
            ready(&mut g);
            for t in [At::Player(A), At::Planeswalker(s)] {
                let mut h = g.clone();
                let ok = apply_attacker_declarations_with_dm(
                    &mut h,
                    &mut CombatState::default(),
                    &mut TriggerQueue::new(),
                    &[AttackerDeclaration {
                        creature: x,
                        target: t.clone(),
                    }],
                    &mut First,
                )
                .is_ok();
                assert_eq!(ok, t == At::Planeswalker(s))
            }
        }
        37798 => {
            for n in [2, 3] {
                let mut g = game();
                for d in &c.faces {
                    g.register_linked_face_definition(d)
                }
                let s = put(&mut g, c);
                let k = g.object(s).unwrap().stable_id;
                let x = unit(&mut g, A);
                let y = unit(&mut g, A);
                let ds = [s, x, y].map(|t| (t, At::Player(B)));
                attack(&mut g, &ds[..n]);
                if n == 2 {
                    g.combat.as_mut().unwrap().attackers.push(AttackerInfo {
                        creature: y,
                        target: At::Player(B),
                    })
                }
                move_to(&mut g, x, GY);
                let q = phase(&mut g, Phase::Combat, Step::EndCombat);
                stack(&mut g, q, s, usize::from(n == 3), vec![]);
                if n == 3 {
                    pop(&mut g)
                }
                let t = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.current_has_card_type(t, Planeswalker), n == 3)
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        ..=37464 => early(c),
        ..=37685 => mid(c),
        _ => late(c),
    }
}
