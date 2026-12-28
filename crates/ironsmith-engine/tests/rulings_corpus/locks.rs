//! Start with the actual spell or ability and verify legal target bindings.
//! Revalidate the same entry after a response and observe resolution.
use super::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, ManaCost, PlayerFilter, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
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
struct Pick(Target);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if c.requirements
            .iter()
            .any(|r| r.legal_targets.contains(&self.0))
        {
            vec![self.0]
        } else {
            First.decide_targets(g, c)
        }
    }
}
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
    let d = if matches!(c.id, 33401 | 70895 | 17421) {
        &c.faces[1]
    } else {
        &c.def
    };
    let zone = if matches!(c.id, 39390 | 39391) {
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
fn set(g: &mut GameState, id: ObjectId, n: i32) {
    change(
        g,
        id,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: PtSublayer::Setting,
        },
    );
    assert_eq!(g.calculated_power(id), Some(n));
}
fn hide(g: &mut GameState, id: ObjectId) {
    change(g, id, Modification::AddAbility(StaticAbility::shroud()));
}
fn cover(g: &mut GameState) {
    let d =
        subject(&json!({"route":"leyline-of-sanctity","faces":["Leyline of Sanctity"]})).remove(0);
    g.create_object_from_definition(&d, B, BF);
    refresh(g);
}
fn pop(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Pick(P(B)))
        .unwrap()
        .expect_complete();
    refresh(g);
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
fn queue(g: &mut GameState, s: ObjectId, t: Target) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|v| v.source == s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(t)).unwrap();
    assert_eq!(g.stack.last().unwrap().targets, vec![t]);
}
fn attacks(g: &mut GameState, s: ObjectId, x: ObjectId) {
    use ironsmith::{AttackerDeclaration, game_loop::apply_attacker_declarations_with_dm};
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut cs = CombatState::default();
    let mut q = TriggerQueue::new();
    refresh(g);
    apply_attacker_declarations_with_dm(
        g,
        &mut cs,
        &mut q,
        &[AttackerDeclaration {
            creature: s,
            target: AttackTarget::Player(B),
        }],
        &mut First,
    )
    .unwrap();
    g.combat = Some(cs);
    q.entries.retain(|v| v.source == s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(O(x))).unwrap();
    assert_eq!(g.stack.last().unwrap().targets, vec![O(x)]);
}
fn upkeep(g: &mut GameState, s: ObjectId, p: PlayerId, t: Target) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    g.turn.active_player = p;
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(t)).unwrap();
}
fn single(c: &Case) {
    let g = &mut game();
    let s = subject_id(g, c);
    if c.id == 46606 && g.counter_count(s, CounterType::Loyalty) == 0 {
        g.add_counters(s, CounterType::Loyalty, 4).unwrap();
    }
    let who = if matches!(c.id, 12225 | 43852 | 46606 | 5422) {
        A
    } else {
        B
    };
    let x = if c.id == 51370 {
        g.create_object_from_definition(&body(1).card_types(vec![Artifact]).build(), A, GY)
    } else {
        unit(g, who)
    };
    let control = unit(g, A);
    g.create_object_from_definition(&body(3).build(), A, Zone::Library);
    if c.id == 63358 {
        g.player_mut(B)
            .unwrap()
            .mana_pool
            .add(ironsmith::ManaSymbol::Blue, 2);
    }
    if matches!(c.id, 26658 | 28839 | 51422) {
        g.untap(s);
        g.remove_summoning_sickness(s);
        attacks(g, s, x);
    } else if c.id == 48530 {
        upkeep(g, s, B, O(x));
        assert_eq!(g.stack[0].targets, vec![O(x)]);
    } else {
        let i = match c.id {
            8290 | 5422 | 12225 => usize::MAX,
            25966 => 2,
            38995 | 46606 | 60871 => 1,
            _ => 0,
        };
        if c.id == 10302 {
            let h = &mut g.clone();
            announce(h, s, i, vec![]);
            pop(h);
            assert_eq!(h.battlefield, g.battlefield);
        }
        announce(g, s, i, vec![O(x)]);
    }
    if c.id == 5422 {
        g.move_object_by_effect(s, GY).unwrap();
    }
    if c.id == 10302 {
        let h = &mut g.clone();
        change(
            h,
            x,
            Modification::AddAbility(StaticAbility::indestructible()),
        );
        pop(h);
        assert!(h.battlefield.contains(&x));
        assert_eq!(h.battlefield.len(), g.battlefield.len() + 1);
    }
    if c.id == 51422 {
        let h = &mut g.clone();
        pop(h);
        set(h, x, 6);
        assert!(!h.can_block(x));
    }
    match c.id {
        12225 => {
            g.add_counters(x, PLUS, 1).unwrap();
        }
        51422 => set(g, x, 6),
        51370 => {
            g.move_object_by_effect(x, Zone::Exile).unwrap();
        }
        _ => hide(g, x),
    }
    let before = g.battlefield.clone();
    let source_name = g.current_name(s);
    let counters = g.counter_count(s, PLUS);
    assert!(invalid(g), "target must be illegal");
    pop(g);
    assert_eq!(g.battlefield, before);
    assert!(g.stack.is_empty());
    assert_eq!(g.player(A).unwrap().life, 20);
    assert_eq!(g.player(B).unwrap().life, 20);
    assert_eq!(g.player(A).unwrap().library.len(), 1);
    assert_eq!(g.calculated_power(control), Some(2));
    if c.id != 51370 {
        assert_eq!(g.damage_on(x), 0);
        assert_eq!(g.counter_count(x, PLUS), u32::from(c.id == 12225));
    }
    if before.contains(&s) {
        assert_eq!(g.current_name(s), source_name);
        assert_eq!(g.damage_on(s), 0);
        assert_eq!(g.counter_count(s, PLUS), counters);
    }
    if c.id == 51422 {
        assert!(g.can_block(x));
    }
    if c.id == 63358 {
        assert_eq!(g.player(B).unwrap().mana_pool.total(), 2);
    }
    if c.id == 46606 {
        use ironsmith::{EffectContext, EffectExecutor, effects::DealDamageEffect};
        let old = g.counter_count(s, CounterType::Loyalty);
        assert!(old > 0);
        DealDamageEffect::new(1, ChooseSpec::SpecificObject(s))
            .execute(g, &mut EffectContext::new_default(x, B))
            .unwrap();
        assert_eq!(g.counter_count(s, CounterType::Loyalty), old - 1);
    }
}
fn players(c: &Case) {
    let g = &mut game();
    let s = subject_id(g, c);
    let a = unit(g, A);
    let x = unit(g, B);
    g.create_object_from_definition(&body(1).build(), A, Zone::Library);
    g.create_object_from_definition(&body(1).build(), B, Zone::Hand);
    if c.id == 31024 {
        announce(g, s, 0, vec![P(B)]);
        for n in [9, 10, 11] {
            let h = &mut g.clone();
            h.player_mut(B).unwrap().life = n;
            assert!(!invalid(h));
            pop(h);
            assert_eq!(h.player(B).unwrap().life, if n == 10 { 0 } else { n });
        }
        return;
    }
    if c.id == 9099 {
        for p in [A, B] {
            for _ in 0..4 {
                g.create_object_from_definition(&body(1).card_types(vec![Land]).build(), p, BF);
            }
        }
    }
    match c.id {
        6899 => {
            announce(g, s, 0, vec![O(a)]);
            hide(g, a);
        }
        31021 => {
            g.move_object_by_effect(s, GY).unwrap();
            queue(g, s, P(B));
            cover(g);
        }
        32890 => {
            let h = &mut g.clone();
            cover(h);
            upkeep(h, s, A, P(B));
            assert!(h.stack.is_empty());
            assert!(h.player(A).unwrap().hand.is_empty());
            upkeep(g, s, A, P(B));
            assert_eq!(g.stack[0].targets, vec![P(B)]);
            cover(g);
        }
        46432 => {
            announce(g, s, 0, vec![P(A), P(B)]);
            cover(g);
        }
        _ => {
            announce(g, s, if c.id == 45170 { 2 } else { 0 }, vec![P(B)]);
            if c.id == 38134 {
                let e = g.stack.pop().unwrap();
                g.push_to_stack(e.with_x(3));
            }
            cover(g);
        }
    }
    assert_eq!(invalid(g), c.id != 46432);
    let before = g.battlefield.len();
    pop(g);
    assert_eq!(g.battlefield.len(), before + usize::from(c.id == 46432));
    assert_eq!(g.current_controller(a), Some(A));
    assert_eq!(g.damage_on(x), 0);
    for p in [A, B] {
        assert_eq!(g.player(p).unwrap().life, 20);
    }
    assert_eq!(g.player(B).unwrap().hand.len(), 1);
    assert_eq!(g.player(A).unwrap().library.len(), 1);
}
fn counter(c: &Case) {
    let g = &mut game();
    let x = unit(g, A);
    g.create_object_from_definition(&body(2).build(), A, Zone::Library);
    let d = CardDefinitionBuilder::new(CardId::new(), "Threat")
        .card_types(vec![Instant])
        .with_spell_effect(vec![Effect::tap(ChooseSpec::target_creature())])
        .build();
    let y = g.create_object_from_definition(&d, B, ST);
    g.push_to_stack(StackEntry::new(y, B).with_targets(vec![O(x)]));
    let s = subject_id(g, c);
    announce(g, s, 0, vec![O(y)]);
    if matches!(c.id, 25364 | 59449) {
        g.move_object_by_effect(s, GY).unwrap();
    }
    for stays in [false, true] {
        let h = &mut g.clone();
        if stays {
            hide(h, x);
        } else if c.id == 45808 {
            h.set_current_controller(x, B).unwrap();
            refresh(h);
        } else {
            h.move_object_by_effect(x, GY).unwrap();
        }
        assert_eq!(invalid(h), !stays);
        pop(h);
        assert_eq!(h.stack.len(), usize::from(!stays));
        assert_eq!(
            h.player(A).unwrap().hand.len(),
            usize::from(stays && c.id == 36337)
        );
    }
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
fn graves(c: &Case) {
    let g = &mut game();
    let s = subject_id(g, c);
    if matches!(c.id, 39390 | 39391) {
        let xs = (0..5)
            .map(|_| g.create_object_from_definition(&body(1).build(), B, GY))
            .collect::<Vec<_>>();
        announce(g, s, usize::MAX, xs.iter().copied().map(O).collect());
        let gone = if c.id == 39390 { 5 } else { 4 };
        for &x in xs.iter().take(gone) {
            g.move_object_by_effect(x, Zone::Hand).unwrap();
        }
        assert_eq!(invalid(g), gone == 5);
        pop(g);
        assert_eq!(g.exile.len(), 5 - gone);
        assert_eq!(g.player(A).unwrap().hand.len(), usize::from(gone == 4));
        assert_eq!(g.player(A).unwrap().graveyard.contains(&s), gone == 5);
        return;
    }
    let observer = watch(g, A);
    for _ in 0..3 {
        g.create_object_from_definition(&body(1).build(), A, Zone::Library);
    }
    let x = match c.id {
        48508 | 66534 => g.create_object_from_definition(&body(1).build(), A, GY),
        3584 => unit(g, A),
        _ => unit(g, B),
    };
    for branch in 0..=2 {
        let h = &mut g.clone();
        let ts = if branch == 0 { vec![] } else { vec![O(x)] };
        announce(h, s, if c.id == 3584 { 1 } else { usize::MAX }, ts);
        if c.id == 48508 {
            h.move_object_by_effect(s, Zone::Exile).unwrap();
        }
        if branch == 1 {
            h.move_object_by_effect(x, Zone::Exile).unwrap();
        }
        assert_eq!(invalid(h), branch == 1);
        let before = h.battlefield.len();
        pop(h);
        let ok = branch != 1;
        match c.id {
            3584 | 66534 => assert_eq!(
                h.player(A).unwrap().mana_pool.total(),
                u32::from(ok) * if c.id == 3584 { 1 } else { 2 }
            ),
            32683 => assert_eq!(h.ring_temptations(A), u32::from(ok)),
            39581 => assert_eq!(
                h.battlefield.len(),
                before + 6 * usize::from(ok) - usize::from(branch == 2)
            ),
            48508 => {
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(h, &mut q).unwrap();
                assert_eq!(
                    q.entries.iter().filter(|e| e.source == observer).count(),
                    usize::from(ok)
                );
            }
            _ => unreachable!(),
        }
    }
}
struct Both([Target; 2]);
impl DecisionMaker for Both {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let out: Vec<_> = self
            .0
            .iter()
            .copied()
            .filter(|t| c.requirements.iter().any(|r| r.legal_targets.contains(t)))
            .collect();
        assert!(
            !out.is_empty(),
            "expected target unavailable in actual casting prompt"
        );
        out
    }
}
fn pair(c: &Case) {
    let g = &mut game();
    let s = match c.id {
        23563 | 64204 => g.create_object_from_definition(&c.def, A, Zone::Hand),
        31828 => g.create_object_from_definition(&c.def, A, ST),
        _ => subject_id(g, c),
    };
    let x =
        g.create_object_from_definition(&body(2).subtypes(vec![Subtype::Dinosaur]).build(), A, BF);
    let y = unit(g, B);
    let mut first = O(x);
    let mut second = O(y);
    match c.id {
        23563 => {
            let d = body(1)
                .card_types(vec![Artifact])
                .subtypes(vec![Subtype::Equipment])
                .build();
            let e = g.create_object_from_definition(&d, B, BF);
            assert!(g.attach_object_to_target(e, AttachmentTarget::Object(x)));
            second = O(e);
        }
        34416 => {
            first = P(B);
            second = O(x);
        }
        36041 => first = P(B),
        18263 => {
            g.add_counters(s, CounterType::Charge, 3).unwrap();
            first = P(B);
        }
        64204 => {
            unit(g, A);
            unit(g, A);
            second = P(B);
        }
        764 => second = O(g.create_object_from_definition(&body(1).build(), A, GY)),
        71922 => {
            for p in [A, B] {
                g.create_object_from_definition(&body(1).build(), p, Zone::Library);
            }
        }
        _ => {}
    }
    let key = g.object(s).unwrap().stable_id;
    let mut both = Both([first, second]);
    if c.id == 31828 {
        g.push_to_stack(StackEntry::new(s, A));
        pop(g);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(g, &mut q, &mut both).unwrap();
    } else if matches!(c.id, 18263 | 23563 | 64204) {
        super::myriad::fund(
            g,
            match c.id {
                18263 => "4",
                23563 => "2r",
                _ => "gg",
            },
        );
        let a = ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .into_iter()
            .find(|a| match a {
                ironsmith::LegalAction::CastSpell { spell_id, .. } => *spell_id == s,
                ironsmith::LegalAction::ActivateAbility { source, .. } => *source == s,
                _ => false,
            })
            .expect("legal pair action");
        super::myriad::act(g, A, a, &mut both).unwrap();
    } else {
        announce(
            g,
            s,
            match c.id {
                25978 | 31703 | 34416 => 1,
                67564 => usize::MAX,
                _ => 0,
            },
            vec![first, second],
        );
    }
    if matches!(c.id, 31828 | 18263 | 23563 | 64204) {
        assert_eq!(
            g.stack.last().unwrap().targets,
            vec![first, second],
            "both targets on stack"
        );
        let h = &mut g.clone();
        pop(h);
        match c.id {
            18263 => assert_eq!(
                (h.damage_on(y), h.player(B).unwrap().life),
                (3, 17),
                "both targets legal"
            ),
            23563 => {
                assert_eq!(h.damage_on(x), 5);
                let O(equipment) = second else { unreachable!() };
                let key = g.object(equipment).unwrap().stable_id;
                assert!(h.exile.contains(&h.find_object_by_stable_id(key).unwrap()));
            }
            64204 => assert_eq!(h.damage_on(x), 2),
            _ => assert_eq!(h.damage_on(y), 2),
        }
    }
    for branch in 1..=3 {
        if c.id == 23563 && branch != 1 {
            continue;
        }
        let h = &mut g.clone();
        let a = branch & 1 != 0;
        let b = branch & 2 != 0;
        for (t, bad) in [(first, a), (second, b)] {
            if bad {
                match t {
                    P(_) => cover(h),
                    O(z) if h.object(z).unwrap().zone == GY => {
                        h.move_object_by_effect(z, Zone::Exile).unwrap();
                    }
                    O(z) => hide(h, z),
                }
            }
        }
        if c.id != 23563 {
            assert_eq!(invalid(h), a && b);
        }
        pop(h);
        match c.id {
            23563 => {
                if let O(z) = second {
                    assert!(h.battlefield.contains(&z));
                }
                assert_eq!(h.damage_on(x), 0);
            }
            34416 => {
                assert_eq!(h.current_controller(x), Some(A));
                assert!(h.stack.is_empty());
            }
            36041 => {
                assert_eq!(h.turn_store.extra_turns.len(), usize::from(!a));
                assert_eq!(h.battlefield.contains(&y), b);
                let z = h.find_object_by_stable_id(key).unwrap();
                assert_eq!(
                    h.object(z).unwrap().zone,
                    if a && b { GY } else { Zone::Exile }
                );
            }
            764 => {
                assert_eq!(
                    h.player(A).unwrap().hand.len(),
                    usize::from(!a) + usize::from(!b)
                );
            }
            71922 => {
                for (p, bad) in [(A, a), (B, b)] {
                    assert_eq!(h.player(p).unwrap().library.len(), usize::from(bad));
                    assert_eq!(h.player(p).unwrap().graveyard.len(), usize::from(!bad));
                }
            }
            18263 => {
                assert_eq!(h.damage_on(y), if b { 0 } else { 3 });
                assert_eq!(h.player(B).unwrap().life, if a { 20 } else { 17 });
            }
            64204 => {
                if a {
                    assert_eq!(h.damage_on(x), 0);
                }
            }
            _ => {
                assert_eq!(h.damage_on(x), 0);
                assert_eq!(h.damage_on(y), 0);
                if c.id == 33957 {
                    assert_eq!(h.counter_count(x, PLUS), u32::from(!a));
                }
            }
        }
    }
}
fn size(c: &Case) {
    let g = &mut game();
    let s = if c.id == 51986 {
        let x = g.create_object_from_definition(&c.def, A, ST);
        x
    } else {
        subject_id(g, c)
    };
    if matches!(c.id, 1551 | 9833 | 35574) {
        let x = g.create_object_from_definition(&body(1).build(), A, GY);
        set(g, s, 2);
        announce(g, s, usize::MAX, vec![O(x)]);
        change(
            g,
            s,
            Modification::SetPowerToughness {
                power: 0.into(),
                toughness: 2.into(),
                sublayer: PtSublayer::Setting,
            },
        );
        if c.id == 35574 {
            let h = &mut g.clone();
            h.move_object_by_effect(s, GY).unwrap();
            assert!(invalid(h));
            pop(h);
            assert!(h.player(A).unwrap().graveyard.contains(&x));
        }
        assert!(invalid(g));
        pop(g);
        assert!(g.player(A).unwrap().graveyard.contains(&x));
        return;
    }
    let n = match c.id {
        33501 => 4,
        24401 | 26408 | 26877 | 69123 | 69842 | 76088 => 2,
        _ => 1,
    };
    let mut d = body(n);
    if c.id == 26877 {
        d = d.power_toughness(PowerToughness::fixed(1, 2));
    }
    let x = g.create_object_from_definition(&d.build(), if c.id == 69842 { A } else { B }, BF);
    let other = if matches!(c.id, 69123 | 69842 | 76088) {
        Some(g.create_object_from_definition(&body(1).build(), A, BF))
    } else {
        None
    };
    if c.id == 50788 {
        g.turn.active_player = B;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let mut cs = CombatState::default();
        cs.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(A),
        });
        g.combat = Some(cs);
    }
    if c.id == 76326 {
        super::myriad::fund(g, "1uu");
    }
    let key = g.object(s).unwrap().stable_id;
    if c.id == 51986 {
        g.push_to_stack(StackEntry::new(s, A));
        pop(g);
        let z = g.find_object_by_stable_id(key).unwrap();
        queue(g, z, O(x));
    } else {
        announce(g, s, if c.id == 48385 { usize::MAX } else { 0 }, vec![O(x)]);
    }
    if matches!(c.id, 26408 | 76088) {
        let h = &mut g.clone();
        pop(h);
        assert!(h.battlefield.contains(&x));
        if let Some(y) = other {
            set(g, y, 3);
        } else {
            for _ in 0..2 {
                g.create_object_from_definition(&body(1).build(), A, GY);
            }
        }
        assert!(!invalid(g));
        pop(g);
        assert!(!g.battlefield.contains(&x));
        return;
    }
    let h = &mut g.clone();
    pop(h);
    match c.id {
        19304 | 28058 => {
            set(h, x, 8);
            assert!(!h.can_block(x));
        }
        5852 | 51986 | 76326 => {
            set(h, x, 8);
            assert_eq!(h.current_controller(x), Some(A));
        }
        37419 => assert!(h.is_tapped(x)),
        48385 => assert_eq!(h.calculated_power(x), Some(2)),
        69842 => assert_eq!(h.counter_count(x, PLUS), 1),
        _ => assert!(
            !h.battlefield.contains(&x),
            "unchanged target should be removed"
        ),
    }
    if let Some(y) = other {
        set(g, y, 6);
    } else {
        set(
            g,
            x,
            match c.id {
                33501 => 2,
                26877 => 2,
                _ => 8,
            },
        );
    }
    assert!(
        invalid(g),
        "power/toughness eligibility must be checked at resolution"
    );
    pop(g);
    assert!(g.battlefield.contains(&x));
    assert!(!g.is_tapped(x));
    assert!(g.can_block(x));
    assert_eq!(
        g.current_controller(x),
        Some(if c.id == 69842 { A } else { B })
    );
    assert_eq!(g.counter_count(x, PLUS), 0);
    if c.id == 17421 {
        let now = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(now).unwrap().zone, GY);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "creature" => single(c),
        "pair" => pair(c),
        "player" => players(c),
        "counter" => counter(c),
        "grave" => graves(c),
        "size" => size(c),
        _ => unreachable!(),
    }
}
