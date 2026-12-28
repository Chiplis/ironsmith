//! Exercise target cardinalities, mandatory choices and small libraries.
use super::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    CombatState, DecisionMaker, Effect, ManaCost, PlayerFilter, StackEntry, StaticAbility, Step,
    Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    object::AttachmentTarget,
    resolution::ResolutionProgram as Program,
    triggers::Trigger,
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
fn subject_id(g: &mut GameState, c: &Case) -> ObjectId {
    let d = if matches!(c.id, 2707 | 49038) {
        &c.faces[1]
    } else {
        &c.def
    };
    let zone = if matches!(c.id, 60077) {
        GY
    } else if d
        .card
        .card_types
        .iter()
        .any(|t| matches!(t, Instant | Sorcery))
    {
        ST
    } else {
        BF
    };
    g.create_object_from_definition(d, A, zone)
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
fn watch(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Shuffle observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            Trigger::player_shuffles_library(PlayerFilter::Specific(p), false, false),
            vec![Effect::gain_life(1)],
        )
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield)
}
use ironsmith::{
    LegalAction, ManaSymbol, compute_legal_actions,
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
fn cast(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>, x: u32) {
    use ManaSymbol::*;
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (m, n) = match pip[0] {
            Generic(n) => (Colorless, n as u32),
            X => (Colorless, x),
            m => (m, 1),
        };
        if n > 0 {
            g.player_mut(A).unwrap().mana_pool.add(m, n);
        }
    }
    let action = compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("payable spell");
    super::myriad::act(
        g,
        A,
        action,
        &mut Choice {
            ts: ts.clone(),
            yes: false,
            x,
        },
    )
    .unwrap();
    assert_eq!(g.stack[0].targets, ts);
}
// Use a real zone change to capture the triggering object and linked ability.
fn entered(g: &mut GameState, c: &Case, mut ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::move_to_zone(
            ironsmith::ChooseSpec::SpecificObject(id),
            BF,
            false,
        )],
    ));
    pop_as(g, false);
    let entered = g.find_object_by_stable_id(stable).unwrap();
    if c.id == 52659 {
        ts.push(O(entered));
    }
    let mut q = pending(g, entered);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choice {
            ts: ts.clone(),
            yes: false,
            x: 0,
        },
    )
    .unwrap();
    assert_eq!(g.stack[0].targets, ts);
    entered
}
fn empty(c: &Case) {
    let g = &mut game();
    stock(g, A, 1);
    if c.id == 2707 {
        let s = subject_id(g, c);
        let x = unit(g, A);
        let y = unit(g, B);
        for target in [false, true] {
            let h = &mut g.clone();
            announce(h, s, 0, if target { vec![O(y)] } else { vec![] });
            if target {
                hide(h, y);
            }
            pop(h);
            assert_eq!(
                h.object_has_ability(x, &StaticAbility::vigilance()),
                !target
            );
        }
        return;
    }
    if c.id == 49038 {
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        let x = unit(g, A);
        let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let key = g.object(s).unwrap().stable_id;
        super::myriad::fund(g, "3g");
        let action = LegalAction::CastSpell {
            spell_id: s,
            casting_method: ironsmith::CastingMethod::SplitOtherHalf,
            from_zone: Zone::Hand,
        };
        assert!(compute_legal_actions(g, A).unwrap().contains(&action));
        super::myriad::act(
            g,
            A,
            action,
            &mut Choice {
                ts: vec![],
                yes: false,
                x: 0,
            },
        )
        .unwrap();
        assert!(g.stack[0].targets.is_empty());
        pop(g);
        assert_eq!(g.counter_count(x, PLUS), 0);
        let e = g.find_object_by_stable_id(key).unwrap();
        assert!(g.is_adventure_exiled(e));
        super::myriad::fund(g, "1r");
        assert!(
            compute_legal_actions(g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==e))
        );
        return;
    }
    if c.id == 7721 {
        for who in [A, B] {
            let h = &mut g.clone();
            let x = unit(h, who);
            cast(h, &c.def, vec![], 0);
            pop(h);
            assert_eq!(h.is_tapped(x), who == B);
            assert_eq!(
                h.object_has_ability(x, &StaticAbility::lifelink()),
                who == A
            );
        }
        return;
    }
    if c.id == 64850 {
        let x = unit(g, A);
        let y = unit(g, B);
        g.tap(x);
        g.tap(y);
        for n in 0..=2 {
            let h = &mut g.clone();
            cast(h, &c.def, vec![O(x), O(y)][..n].to_vec(), 0);
            pop(h);
            for (i, t) in [x, y].into_iter().enumerate() {
                assert_eq!(h.is_tapped(t), i >= n);
                assert_eq!(h.calculated_power(t), Some(if i < n { 4 } else { 2 }));
            }
        }
        return;
    }
    if c.id == 11298 {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareBlockers);
        let mut combat = CombatState::default();
        combat.block_declaration_complete = true;
        g.combat = Some(combat);
    }
    if matches!(c.id, 40106 | 58773) {
        g.create_object_from_definition(&body(1).build(), A, Zone::Hand);
    }
    let watcher = watch(g, A);
    for x in if c.id == 23895 { vec![0, 3] } else { vec![0] } {
        let h = &mut g.clone();
        cast(h, &c.def, vec![], x);
        let spell = h.stack[0].object_id;
        let k = h.object(spell).unwrap().stable_id;
        pop(h);
        assert_eq!(h.player(B).unwrap().life, 20);
        assert_eq!(
            h.player(A).unwrap().life,
            if c.id == 70155 { 22 } else { 20 }
        );
        assert_eq!(
            h.player(A).unwrap().hand.len(),
            usize::from(matches!(
                c.id,
                13904 | 13906 | 24775 | 28466 | 32408 | 54712 | 71753
            ))
        );
        assert_eq!(h.battlefield.len(), 1);
        if c.id == 57745 {
            assert_eq!(
                h.object(h.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                Zone::Library
            );
        }
        if matches!(c.id, 57745 | 70155) {
            assert_eq!(
                pending(h, watcher).entries.len(),
                usize::from(c.id == 57745)
            );
        }
        if matches!(c.id, 40106 | 58773) {
            assert_eq!(
                h.player(A).unwrap().graveyard.len(),
                if c.id == 58773 { 1 } else { 2 }
            );
        }
    }
}
fn optional(c: &Case) {
    let g = &mut game();
    if c.id == 52248 {
        let y = unit(g, B);
        let s = entered(g, c, vec![]);
        pop(g);
        assert_eq!(g.damage_on(y), 0);
        assert_eq!(g.damage_on(s), 0);
        return;
    }
    let s = subject_id(g, c);
    let stable = g.object(s).unwrap().stable_id;
    let x = unit(g, A);
    let y = unit(g, B);
    match c.id {
        7872 | 27090 | 45545 => {
            let art =
                g.create_object_from_definition(&body(1).card_types(vec![Artifact]).build(), A, BF);
            let l = g.create_object_from_definition(&body(1).card_types(vec![Land]).build(), A, BF);
            let m = g.create_object_from_definition(&body(1).card_types(vec![Land]).build(), A, BF);
            let targets = match c.id {
                7872 => vec![art, x, m],
                45545 => vec![x, y, l, m],
                _ => vec![x, y],
            };
            for n in 0..=targets.len() {
                let h = &mut g.clone();
                for &t in &targets {
                    h.tap(t);
                }
                let ts = targets[..n].iter().copied().map(O).collect();
                announce(h, s, 0, ts);
                if c.id == 7872 {
                    h.move_object_by_effect(s, GY).unwrap();
                }
                pop(h);
                for (i, &t) in targets.iter().enumerate() {
                    let yes = i < n;
                    match c.id {
                        7872 => assert_eq!(h.battlefield.contains(&t), !yes),
                        45545 => assert_eq!(h.is_tapped(t), !yes),
                        _ => assert_eq!(h.can_block(t), !yes),
                    }
                }
            }
        }
        32720 => {
            g.move_object_by_effect(s, GY).unwrap();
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
            assert!(g.stack[0].targets.is_empty());
            pop(g);
            assert!(
                g.exile
                    .contains(&g.find_object_by_stable_id(stable).unwrap())
            );
        }
        37703 => {
            let a =
                g.create_object_from_definition(&body(1).card_types(vec![Artifact]).build(), A, BF);
            announce(g, s, 0, vec![]);
            pop(g);
            assert_eq!(g.damage_on(y), 0);
            assert_eq!(g.damage_on(s), 0);
            assert_eq!(g.battlefield.contains(&a), c.id != 37703);
        }
        15814 => {
            g.add_counters(s, CounterType::Plot, 5).unwrap();
            announce(g, s, usize::MAX, vec![]);
            pop(g);
            assert!(!g.battlefield.contains(&s));
            assert!(g.battlefield.contains(&x));
        }
        53480 | 57806 => {
            if c.id == 53480 {
                super::myriad::fund(g, "w");
            }
            let a = compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
                .unwrap();
            super::myriad::act(
                g,
                A,
                a,
                &mut Choice {
                    ts: vec![],
                    yes: false,
                    x: 0,
                },
            )
            .unwrap();
            assert!(!g.battlefield.contains(&s));
            assert!(g.stack[0].targets.is_empty());
            pop(g);
            assert_eq!(g.player(A).unwrap().life, 20);
        }
        60077 | 63852 | 74000 => {
            let z = match c.id {
                60077 => g.create_object_from_definition(&body(1).build(), A, GY),
                74000 => g.create_object_from_definition(
                    &body(1).card_types(vec![Artifact]).build(),
                    B,
                    BF,
                ),
                _ => x,
            };
            for target in [false, true] {
                let h = &mut g.clone();
                let ts = if target { vec![O(z)] } else { vec![] };
                if c.id == 74000 {
                    let mut t = CombatState::default();
                    t.attackers.push(AttackerInfo {
                        creature: s,
                        target: AttackTarget::Player(B),
                    });
                    execute_combat_damage_step(h, &t, false);
                    let mut q = pending(h, s);
                    assert_eq!(q.entries.len(), 1);
                    put_triggers_on_stack_with_dm(
                        h,
                        &mut q,
                        &mut Choice {
                            ts: ts.clone(),
                            yes: true,
                            x: 0,
                        },
                    )
                    .unwrap();
                    assert_eq!(h.stack[0].targets, ts);
                } else {
                    announce(h, s, if c.id == 60077 { usize::MAX } else { 1 }, ts);
                }
                if target {
                    h.move_object_by_effect(z, Zone::Exile).unwrap();
                }
                pop(h);
                match c.id {
                    60077 => assert_eq!(
                        h.battlefield
                            .contains(&h.find_object_by_stable_id(stable).unwrap()),
                        !target
                    ),
                    63852 => assert_eq!(h.player(A).unwrap().life, if target { 20 } else { 22 }),
                    _ => assert_eq!(h.counter_count(s, PLUS), u32::from(!target)),
                }
            }
        }
        _ => unreachable!(),
    }
}
fn limited(c: &Case) {
    let g = &mut game();
    let s = subject_id(g, c);
    let a = g.create_object_from_definition(
        &body(2).card_types(vec![Creature, Artifact]).build(),
        A,
        BF,
    );
    let b = unit(g, B);
    let d = unit(g, A);
    let l = g.create_object_from_definition(&body(1).card_types(vec![Land]).build(), A, BF);
    let e = g.create_object_from_definition(&body(1).card_types(vec![Enchantment]).build(), A, BF);
    let t = g.create_object_from_definition(&body(1).build(), B, ST);
    g.push_to_stack(StackEntry::new(t, B));
    let w = watch(g, B);
    if c.id == 18264 {
        g.add_counters(s, CounterType::Charge, 2).unwrap();
    }
    let i = if c.id == 18264 { usize::MAX } else { 0 };
    let (_, p) = program(g, s, i);
    let r = reqs(g, &p, A, Some(s), None);
    let ok = |ts: &[Target]| build_target_assignments(&r, ts, 0).is_ok();
    assert!(!ok(&[]), "a target is mandatory");
    let ts = match c.id {
        2910 | 24171 => {
            let n = if c.id == 2910 { 2 } else { 3 };
            let ts = [O(a), O(b), O(d), O(unit(g, B))];
            for count in 1..=4 {
                assert_eq!(ok(&ts[..count]), count <= n);
            }
            return;
        }
        3462 => {
            assert!(!ok(&[O(a), O(b), O(a)]));
            vec![O(a), O(b), O(d)]
        }
        16008 => {
            assert!(!ok(&[O(a), O(e), O(l)]));
            vec![O(a), O(a), O(e), O(l)]
        }
        26216 => {
            assert!(!ok(&[O(b)]));
            assert!(!ok(&[O(l)]));
            vec![O(b), O(l)]
        }
        38328 | 49139 | 55360 => {
            assert!(!ok(&[O(a)]));
            assert!(!ok(&[O(a), O(a)]));
            vec![O(a), O(b)]
        }
        69509 => {
            assert!(!ok(&[O(a)]));
            vec![O(t)]
        }
        _ => {
            assert!(!ok(&[O(b)]));
            vec![P(B)]
        }
    };
    announce(g, s, i, ts);
    if c.id == 26216 {
        for n in 1..=3 {
            let h = &mut g.clone();
            if n & 1 != 0 {
                hide(h, b);
            }
            if n & 2 != 0 {
                hide(h, l);
            }
            assert_eq!(invalid(h), n == 3);
            pop(h);
            assert_eq!(h.damage_on(b), if n & 1 == 0 { 6 } else { 0 });
            assert_eq!(h.battlefield.contains(&l), n & 2 != 0);
            assert_eq!(
                h.battlefield
                    .iter()
                    .filter(|&&x| h.current_name(x).as_deref() == Some("New Planet"))
                    .count(),
                usize::from(n != 3)
            );
        }
        return;
    }
    if c.id == 55360 {
        g.move_object_by_effect(a, GY).unwrap();
    }
    if c.id == 18264 {
        g.move_object_by_effect(s, GY).unwrap();
    }
    pop(g);
    match c.id {
        3462 => assert_eq!(
            [a, b, d].map(|z| g.calculated_power(z)),
            [Some(5), Some(4), Some(3)]
        ),
        16008 => assert!([a, e, l].iter().all(|x| !g.battlefield.contains(x))),
        38328 => assert_eq!(g.calculated_power(b), Some(1)),
        49139 => assert_eq!([a, b].map(|z| g.damage_on(z)), [3, 3]),
        55360 => assert_eq!(g.calculated_power(b), Some(-11)),
        18264 | 60991 => assert_eq!(
            g.player(B).unwrap().life,
            if c.id == 18264 { 18 } else { 17 }
        ),
        41618 | 63203 => assert_eq!(pending(g, w).entries.len(), 1),
        69509 => {
            assert!(g.stack.is_empty());
            assert_eq!(g.counter_count(a, PLUS), 0);
        }
        _ => unreachable!(),
    }
}
fn none(c: &Case) {
    let g = &mut game();
    if matches!(c.id, 45073 | 49189) {
        let mut ts = vec![];
        if c.id == 45073 {
            let x = g.create_object_from_definition(&body(1).card_types(vec![Land]).build(), A, BF);
            ts.push(O(x));
        }
        cast(g, &c.def, ts, 0);
        pop(g);
        assert_eq!(g.battlefield.len(), if c.id == 45073 { 2 } else { 1 });
        let s = *g.battlefield.last().unwrap();
        let mut q = pending(g, s);
        put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
        assert!(g.stack.is_empty());
        return;
    }
    let s = subject_id(g, c);
    match c.id {
        27626 => {
            let t = g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Untargeted")
                    .card_types(vec![Instant])
                    .with_spell_effect(vec![Effect::gain_life(1)])
                    .build(),
                B,
                ST,
            );
            g.push_to_stack(StackEntry::new(t, B));
            announce(g, s, 0, vec![O(t)]);
            g.move_object_by_effect(s, GY).unwrap();
            pop(g);
            assert!(g.stack[0].targets.is_empty());
            pop(g);
            assert_eq!(g.player(B).unwrap().life, 21);
        }
        31709 | 45505 => {
            announce(g, s, usize::from(c.id == 45505), vec![]);
            pop(g);
            assert_eq!(g.player(A).unwrap().life, 20);
        }
        31756 => {
            g.create_object_from_definition(&body(1).build(), B, Zone::Hand);
            announce(g, s, 0, vec![P(B)]);
            pop(g);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        }
        47664 => {
            stock(g, A, 3);
            announce(g, s, 0, vec![]);
            pop(g);
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
        }
        62658 => {
            stock(g, A, 1);
            announce(g, s, 0, vec![P(B)]);
            pop(g);
            assert_eq!(g.player(B).unwrap().life, 20);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        65141 | 74815 => {
            let x = unit(g, B);
            announce(g, s, 0, vec![O(x)]);
            pop(g);
            assert_eq!(g.player(A).unwrap().life, 20);
            if c.id == 65141 {
                assert_eq!(g.calculated_power(x), Some(4));
            } else {
                assert_eq!(g.damage_on(x), 3);
            }
        }
        66786 => {
            let y = g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Walker")
                    .card_types(vec![Planeswalker])
                    .loyalty(3)
                    .build(),
                B,
                BF,
            );
            announce(g, s, 0, vec![O(y)]);
            pop(g);
            assert!(!g.battlefield.contains(&y));
        }
        _ => unreachable!(),
    }
}
fn few(c: &Case) {
    let g = &mut game();
    if c.id == 47951 {
        stock(g, A, 2);
        entered(g, c, vec![]);
        pop(g);
        assert!(g.player(A).unwrap().library.is_empty());
        assert_eq!(g.exile.len(), 2);
        assert!(g.exile.iter().all(|&x| g.is_face_down(x)));
        return;
    }
    let s = subject_id(g, c);
    match c.id {
        5362 | 6675 | 9176 | 13752 => {
            for _ in 0..if c.id == 13752 { 3 } else { 1 } {
                unit(g, A);
                unit(g, B);
            }
            announce(g, s, 0, vec![]);
            pop_as(g, c.id != 13752);
            for p in [A, B] {
                assert_eq!(
                    g.player(p)
                        .unwrap()
                        .graveyard
                        .iter()
                        .filter(|&&x| g.object(x).unwrap().card_types.contains(&Creature))
                        .count(),
                    if c.id == 13752 { 3 } else { 1 }
                );
            }
        }
        17898 | 22141 | 62385 | 65737 => {
            stock(g, A, 2);
            if c.id == 17898 {
                g.create_object_from_definition(&body(1).build(), A, GY);
            }
            announce(g, s, 0, vec![]);
            if c.id == 62385 {
                let e = g.stack.pop().unwrap();
                g.push_to_stack(e.with_x(4));
            }
            pop(g);
            let a = g.player(A).unwrap();
            match c.id {
                17898 => {
                    assert_eq!(a.library.len(), 3);
                    assert_eq!(a.graveyard.len(), 1);
                }
                62385 => {
                    assert_eq!(a.hand.len(), 2);
                    assert_eq!(a.life, 16);
                    assert_eq!(a.graveyard.len(), 1);
                }
                _ => {
                    assert_eq!(a.hand.len(), 1);
                    assert_eq!(a.library.len(), 1);
                    assert!(g.exile.is_empty());
                }
            }
        }
        20724 => {
            for n in 0..=2 {
                let h = &mut g.clone();
                for _ in 0..n {
                    h.create_object_from_definition(
                        &body(2).subtypes(vec![Subtype::Zombie]).build(),
                        A,
                        BF,
                    );
                }
                announce(h, s, 0, vec![]);
                pop(h);
                assert_eq!(h.battlefield.len(), 1 + n + n / 2);
            }
        }
        34721 | 55978 | 42489 | 64673 => {
            stock(g, B, 3);
            if matches!(c.id, 42489 | 64673) {
                let attacker = if c.id == 42489 {
                    s
                } else {
                    let a = unit(g, A);
                    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(a)));
                    a
                };
                refresh(g);
                damage(g, s, attacker);
            } else {
                announce(g, s, usize::MAX, vec![P(B)]);
                if c.id == 55978 {
                    let e = g.stack.pop().unwrap();
                    g.push_to_stack(e.with_x(5));
                }
            }
            pop(g);
            let b = g.player(B).unwrap();
            assert_eq!(b.graveyard.len(), 3);
            assert!(b.library.is_empty());
        }
        51162 => {
            for _ in 0..3 {
                g.create_object_from_definition(
                    &body(1)
                        .card_types(vec![Land])
                        .subtypes(vec![Subtype::Plains])
                        .build(),
                    A,
                    BF,
                );
            }
            stock(g, B, 1);
            let x = unit(g, B);
            let key = g.object(x).unwrap().stable_id;
            announce(g, s, 0, vec![O(x)]);
            pop(g);
            assert_eq!(
                g.player(B).unwrap().library.first(),
                g.find_object_by_stable_id(key).as_ref()
            );
        }
        66004 => {
            let a = unit(g, A);
            g.create_object_from_definition(&body(1).build(), B, Zone::Hand);
            announce(g, s, 0, vec![P(B)]);
            g.move_object_by_effect(a, GY).unwrap();
            pop(g);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn force(c: &Case) {
    let g = &mut game();
    if c.id == 52659 {
        g.create_object_from_definition(&body(1).card_types(vec![Artifact]).build(), A, BF);
        let s = entered(g, c, vec![]);
        let (_, p) = program(g, s, 0);
        let r = reqs(g, &p, A, Some(s), None);
        assert_eq!(r[0].legal_targets, vec![O(s)]);
        assert!(build_target_assignments(&r, &[], 0).is_err());
        let mut h = g.clone();
        pop_as(&mut h, false);
        assert_eq!(h.damage_on(s), 0);
        pop(g);
        assert_eq!(g.damage_on(s), 1);
        return;
    }
    let s = subject_id(g, c);
    let t = match c.id {
        476 | 6869 | 6871 | 51163 => s,
        59971 => g.create_object_from_definition(
            &body(2).subtypes(vec![Subtype::Vampire]).build(),
            A,
            BF,
        ),
        _ => unit(g, A),
    };
    if c.id == 52490 {
        let x = unit(g, B);
        g.move_object_by_effect(x, GY).unwrap();
    }
    refresh(g);
    let (_, p) = program(g, s, 0);
    let r = reqs(g, &p, A, Some(s), None);
    assert!(!r.is_empty());
    assert!(build_target_assignments(&r, &[], 0).is_err());
    assert_eq!(r[0].legal_targets, vec![O(t)]);
    announce(g, s, 0, vec![O(t)]);
    if matches!(c.id, 476 | 6869 | 6871 | 59971) {
        let h = &mut g.clone();
        pop_as(h, false);
        assert!(h.battlefield.contains(&t));
        assert_eq!(h.damage_on(t), 0);
        assert_eq!(h.calculated_power(t), g.calculated_power(t));
    }
    let before = g.calculated_power(t);
    pop(g);
    match c.id {
        476 => assert_eq!(g.exile.len(), 1),
        6869 | 6871 => assert_eq!(g.calculated_power(t), before.map(|v| v - 2)),
        51163 => assert_eq!(g.player(A).unwrap().library.len(), 1),
        _ => assert!(!g.battlefield.contains(&t)),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "force" => force(c),
        "limited" => limited(c),
        "empty" => empty(c),
        "none" => none(c),
        "optional" => optional(c),
        "few" => few(c),
        _ => unreachable!(),
    }
}
