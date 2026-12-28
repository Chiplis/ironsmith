//! Keep the original stable identity while checking zone changes, delayed
//! triggers, which player gets the permanent and which permissions survive.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, ColorSet, CombatState, DecisionMaker,
    Effect, EffectContext, LegalAction, ManaCost, ObjectFilter, ObjectKind, StackEntry, Step,
    Subtype, Supertype, Target, TriggerQueue, TurnRunner, TurnRunnerState, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    execute_effect,
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    static_abilities::StaticAbilityId as Keyword,
};
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const EX: Zone = Zone::Exile;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
const C: PlayerId = PlayerId(2);
#[derive(Default)]
struct Pick {
    decline: bool,
    object: Option<ObjectId>,
    last: bool,
    chooser: Option<PlayerId>,
    target: Option<Target>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept && !self.decline
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.chooser = Some(c.player);
        if let Some(x) = self.object {
            assert!(c.candidates.iter().any(|v| v.legal && v.id == x));
            vec![x]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.last {
            c.options
                .iter()
                .rev()
                .filter(|x| x.legal)
                .take(c.min.max(1))
                .map(|x| x.index)
                .collect()
        } else {
            First.decide_options(g, c)
        }
    }
}
fn actual(r: &str, n: &str) -> CardDefinition {
    super::subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn body() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Human])
        .mana_cost(ManaCost::from_generic(2))
        .power_toughness(PowerToughness::fixed(2, 3))
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    resolve(g, &mut Pick::default());
}
fn all(g: &mut GameState) {
    for _ in 0..g.stack.len() {
        pop(g);
    }
    assert!(g.stack.is_empty());
}
fn gather(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick::default()).unwrap();
}
fn queue(g: &mut GameState) {
    let q = gather(g);
    stack(g, q);
}
fn phase(g: &mut GameState, upkeep: bool) {
    let mut q = TriggerQueue::new();
    TurnRunner::from_state_for_sync(if upkeep {
        TurnRunnerState::Upkeep
    } else {
        TurnRunnerState::EndStep
    })
    .advance(g, &mut q)
    .unwrap();
    stack(g, q);
}
fn end(g: &mut GameState) {
    phase(g, false);
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn cast(g: &mut GameState, d: &CardDefinition, t: Option<Target>) {
    let src = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(src, A).with_targets(t.into_iter().collect()));
    pop(g);
}
fn counter(g: &mut GameState) {
    let t = g.stack.last().unwrap().target_id();
    let src = g.create_object_from_definition(&actual("stifle", "Stifle"), A, Zone::Hand);
    g.turn.priority_player = Some(A);
    fund(g, "u");
    let action = actions(g, A)
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==src))
        .expect("Stifle unavailable for delayed trigger");
    act(
        g,
        A,
        action,
        &mut Pick {
            target: Some(Target::Object(t)),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), 2);
    pop(g);
    assert!(
        g.stack.is_empty(),
        "Stifle resolved but delayed trigger remained"
    );
}
fn effect(g: &mut GameState, p: PlayerId, e: Effect) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, p, vec![e]));
    pop(g);
}
fn printed(g: &mut GameState, src: ObjectId, index: usize, target: Option<Target>) {
    let p = g
        .object(src)
        .unwrap()
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(t) => Some(t.effects.clone()),
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            _ => None,
        })
        .nth(index)
        .unwrap();
    g.push_to_stack(StackEntry::ability(src, A, p).with_targets(target.into_iter().collect()));
    pop(g);
}
fn send(g: &mut GameState, x: ObjectId, z: Zone) {
    let src = g.new_object_id();
    execute_effect(
        g,
        &Effect::move_to_zone(ChooseSpec::SpecificObject(x), z, false),
        &mut EffectContext::new_default(src, A),
    )
    .unwrap();
}
fn die(g: &mut GameState, x: ObjectId) {
    g.mark_damage(x, 99);
    queue(g);
    assert!(!g.battlefield.contains(&x));
}
fn token(g: &mut GameState, p: PlayerId) -> ObjectId {
    let mut d = body().build();
    d.card.is_token = true;
    g.create_token_object_from_definition(&d, p, BF)
}
fn betrayal(c: &Case) {
    let mut g = if c.id == 28360 {
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        g.turn.active_player = A;
        g.turn.turn_number = 2;
        g
    } else {
        game()
    };
    if c.id == 3775 {
        g.create_object_from_definition(&c.def, A, BF);
        g.create_object_from_definition(&actual("grave-betrayal", "Grave Betrayal"), A, BF);
    } else {
        g.create_object_from_definition(&c.def, A, BF);
    }
    if c.id == 28360 {
        g.create_object_from_definition(&c.def, C, BF);
    }
    if c.id == 28357 {
        end(&mut g);
        assert!(g.stack.is_empty());
    }
    let mut keys = vec![];
    for i in 0..if c.id == 28355 { 2 } else { 1 } {
        let mut d = if c.id == 28361 {
            actual("arcbound-worker", "Arcbound Worker")
        } else if c.id == 28356 {
            body().color_indicator(ColorSet::GREEN).build()
        } else {
            body().build()
        };
        d.card.name = format!("Victim {i}");
        let x = g.create_object_from_definition(&d, B, BF);
        if c.id == 28361 {
            g.add_counters(x, PLUS, 4);
        }
        keys.push(g.object(x).unwrap().stable_id);
        g.mark_damage(x, 99);
    }
    let mut q = gather(&mut g);
    if c.id == 28361 {
        q.entries.retain(|e| e.controller == A);
    }
    let n = if matches!(c.id, 28355 | 28360) { 2 } else { 1 };
    assert_eq!(q.entries.len(), n);
    stack(&mut g, q);
    all(&mut g);
    assert_eq!(g.player(B).unwrap().graveyard.len(), keys.len());
    if c.id == 28357 {
        assert_eq!(g.turn.step, Some(Step::End));
        g.next_turn();
    }
    end(&mut g);
    assert_eq!(g.stack.len(), n);
    if c.id == 28358 {
        for again in [false, true] {
            let mut h = g.clone();
            let x = h.find_object_by_stable_id(keys[0]).unwrap();
            let ex = h.move_object_by_effect(x, EX).unwrap();
            let last = if again {
                h.move_object_by_effect(ex, GY).unwrap()
            } else {
                ex
            };
            pop(&mut h);
            assert_eq!(h.object(last).unwrap().zone, if again { GY } else { EX });
        }
    }
    if c.id == 28355 {
        pop(&mut g);
        assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
        assert_eq!(g.stack.len(), 1);
    }
    if c.id == 28360 {
        assert_eq!(g.stack.last().unwrap().controller, C);
    }
    all(&mut g);
    for key in keys {
        let x = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&x));
        assert_eq!(
            g.current_controller(x),
            Some(if c.id == 28360 { C } else { A })
        );
        assert_eq!(g.counter_count(x, PLUS), if c.id == 28361 { 2 } else { 1 });
        assert!(g.current_has_subtype(x, Subtype::Zombie));
        if c.id == 28356 {
            assert!(g.current_has_subtype(x, Subtype::Human));
            assert_eq!(
                g.current_colors(x),
                Some(ColorSet::GREEN.union(ColorSet::BLACK))
            );
        }
        if c.id == 28359 {
            assert_eq!(g.current_colors(x), Some(ColorSet::BLACK));
        }
    }
    if c.id == 3775 {
        assert!(gather(&mut g).entries.is_empty());
        assert_eq!(g.player(A).unwrap().life, 20);
    }
}
fn aura(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let gift = c.id < 30000;
        let x = if matches!(c.id, 36234 | 26785) {
            token(&mut g, A)
        } else {
            g.create_object_from_definition(&body().build(), if c.id == 36230 { B } else { A }, BF)
        };
        let key = g.object(x).unwrap().stable_id;
        if c.id == 36230 {
            g.stage_initial_controller_for_assembly(x, A);
            g.refresh_continuous_state().unwrap();
        }
        let src = g.create_object_from_definition(&c.def, A, BF);
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
        let ak = g.object(src).unwrap().stable_id;
        let dest = if alt && !gift { EX } else { GY };
        match c.id {
            36229 => effect(
                &mut g,
                A,
                if alt {
                    Effect::exile_all(ObjectFilter::permanent())
                } else {
                    Effect::destroy_all(ObjectFilter::permanent())
                },
            ),
            36231 => cast(
                &mut g,
                &if alt {
                    actual("otherworldly-journey", "Otherworldly Journey")
                } else {
                    actual("cloudshift", "Cloudshift")
                },
                Some(Target::Object(x)),
            ),
            36232 => change(&mut g, x, Modification::ChangeController(B)),
            _ => {
                g.move_object_by_effect(x, dest).unwrap();
            }
        }
        queue(&mut g);
        let a = g.find_object_by_stable_id(ak).unwrap();
        assert_eq!(
            g.object(a).unwrap().zone,
            if c.id == 36229 { dest } else { GY }
        );
        if c.id == 36232 {
            assert!(g.stack.is_empty());
            assert_eq!(g.current_controller(x), Some(B));
            continue;
        }
        assert_eq!(g.stack.len(), 1);
        if matches!(c.id, 26785 | 36234) {
            pop(&mut g);
            end(&mut g);
            all(&mut g);
            assert!(g.find_object_by_stable_id(key).is_none());
            assert!(g.battlefield.is_empty());
            continue;
        }
        let before = g.find_object_by_stable_id(key).unwrap();
        if c.id == 36233 {
            let z = if alt { GY } else { EX };
            let last = g.move_object_by_effect(before, z).unwrap();
            pop(&mut g);
            assert_eq!(g.object(last).unwrap().zone, z);
            continue;
        }
        pop(&mut g);
        let now = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(now).unwrap().zone, BF);
        assert_eq!(g.current_controller(now), Some(A));
        if c.id == 36231 {
            if !alt {
                assert_eq!(now, before);
            }
            end(&mut g);
            all(&mut g);
            assert!(g.battlefield.contains(&now));
            assert_eq!(g.counter_count(now, PLUS), 0);
        }
        if c.id == 26784 {
            if alt {
                g.move_object_by_effect(now, EX).unwrap();
            }
            end(&mut g);
            all(&mut g);
            let new = g.find_object_by_stable_id(ak).unwrap();
            assert_eq!(g.object(new).unwrap().zone, if alt { GY } else { BF });
        } else {
            assert!(!g.battlefield.contains(&a));
        }
    }
}
fn kheru(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, BF);
    let d = if c.id == 36661 {
        actual("guardian-automaton", "Guardian Automaton")
    } else {
        body().build()
    };
    let x = if c.id == 36656 {
        src
    } else {
        g.create_object_from_definition(&d, A, GY)
    };
    let key = g.object(x).unwrap().stable_id;
    phase(&mut g, true);
    assert_eq!(g.stack.len(), 1);
    assert!(g.stack[0].targets.is_empty());
    if c.id == 36656 {
        g.move_object_by_effect(src, GY).unwrap();
    }
    fund(&mut g, "2b");
    if c.id == 36660 {
        let y = g.create_object_from_definition(&body().build(), A, GY);
        let other = g.object(y).unwrap().stable_id;
        let mut seen = [false; 2];
        for seed in 1..=16 {
            let mut h = g.clone();
            h.set_random_seed(seed);
            let mut dm = Pick::default();
            resolve(&mut h, &mut dm);
            assert!(dm.chooser.is_none());
            assert_eq!(h.player(A).unwrap().graveyard.len(), 1);
            for (i, k) in [key, other].into_iter().enumerate() {
                seen[i] |= h
                    .battlefield
                    .contains(&h.find_object_by_stable_id(k).unwrap());
            }
        }
        assert_eq!(seen, [true, true]);
        return;
    }
    if c.id == 36662 {
        let mut h = g.clone();
        resolve(
            &mut h,
            &mut Pick {
                decline: true,
                ..Default::default()
            },
        );
        assert_eq!(h.player(A).unwrap().mana_pool.total(), 3);
        assert!(h.player(A).unwrap().graveyard.contains(&x));
    }
    pop(&mut g);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    let id = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&id));
    for k in [Keyword::Flying, Keyword::Trample, Keyword::Haste] {
        assert!(g.current_has_static_ability_id(id, k));
    }
    if c.id == 36657 {
        let mut h = g.clone();
        cast(
            &mut h,
            &actual("cloudshift", "Cloudshift"),
            Some(Target::Object(id)),
        );
        let next = h.find_object_by_stable_id(key).unwrap();
        assert_ne!(next, id);
        assert!(h.battlefield.contains(&next));
        assert!(!h.current_has_static_ability_id(next, Keyword::Flying));
        send(&mut h, next, Zone::Hand);
        assert_eq!(h.player(A).unwrap().hand.len(), 1);
    }
    if c.id == 36658 {
        change(&mut g, id, Modification::RemoveAllAbilities);
        assert!(!g.current_has_static_ability_id(id, Keyword::Flying));
    }
    let mut h = g.clone();
    send(&mut h, id, Zone::Hand);
    assert_eq!(
        h.object(h.find_object_by_stable_id(key).unwrap())
            .unwrap()
            .zone,
        EX
    );
    if c.id == 36661 {
        g.mark_damage(id, 99);
        let q = gather(&mut g);
        assert!(q.entries.is_empty());
        assert!(g.player(A).unwrap().graveyard.is_empty());
    } else {
        end(&mut g);
        assert_eq!(g.stack.len(), 1);
        if c.id == 36659 {
            counter(&mut g);
            g.turn.turn_number += 2;
            end(&mut g);
            assert!(g.stack.is_empty());
            assert!(g.battlefield.contains(&id));
            send(&mut g, id, GY);
        } else {
            pop(&mut g);
        }
    }
    assert_eq!(
        g.object(g.find_object_by_stable_id(key).unwrap())
            .unwrap()
            .zone,
        EX
    );
}
fn bats(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| {
            g.object(id).unwrap().kind == ObjectKind::Token
                && g.current_has_subtype(id, Subtype::Bat)
        })
        .collect()
}
fn attack(g: &mut GameState, x: ObjectId, p: PlayerId) {
    g.turn.active_player = g.current_controller(x).unwrap();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.remove_summoning_sickness(x);
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: x,
        target: AttackTarget::Player(p),
    });
    combat.block_declaration_complete = true;
    g.combat = Some(combat.clone());
    let before = g.player(p).unwrap().life;
    ironsmith::execute_combat_damage_step(g, &combat, false);
    assert_eq!(g.player(p).unwrap().life, before - 1);
    queue(g);
}
fn bat(c: &Case) {
    let mut g = game();
    g.create_object_from_definition(&c.def, A, BF);
    if c.id == 68706 {
        g.create_object_from_definition(&actual("doubling-season", "Doubling Season"), A, BF);
    }
    let mut pairs = vec![];
    for _ in 0..if c.id == 68704 { 2 } else { 1 } {
        let d = body().subtypes(vec![Subtype::Vampire]).build();
        let x = g.create_object_from_definition(&d, if c.id == 68707 { B } else { A }, BF);
        if c.id == 68707 {
            g.stage_initial_controller_for_assembly(x, A);
            g.refresh_continuous_state().unwrap();
        }
        let key = g.object(x).unwrap().stable_id;
        let old = bats(&g);
        die(&mut g, x);
        assert_eq!(g.stack.len(), 1);
        fund(&mut g, "1");
        if c.id == 68703 {
            let mut h = g.clone();
            let grave = h.find_object_by_stable_id(key).unwrap();
            h.move_object_by_effect(grave, Zone::Hand).unwrap();
            pop(&mut h);
            assert!(bats(&h).is_empty());
            assert_eq!(h.player(A).unwrap().mana_pool.total(), 1);
        }
        pop(&mut g);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        let ex = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(ex).unwrap().zone, EX);
        let new: Vec<_> = bats(&g)
            .into_iter()
            .filter(|id| !old.contains(id))
            .collect();
        assert_eq!(new.len(), if c.id == 68706 { 2 } else { 1 });
        for id in new {
            pairs.push((id, key));
        }
    }
    if c.id == 68701 {
        let mut h = g.clone();
        let b = pairs[0].0;
        effect(
            &mut h,
            A,
            Effect::create_token_copy(ChooseSpec::SpecificObject(b)),
        );
        let copy = bats(&h).into_iter().find(|&x| x != b).unwrap();
        attack(&mut h, copy, B);
        assert!(h.stack.is_empty());
        assert_eq!(bats(&h).len(), 2);
        assert_eq!(h.exile.len(), 1);
    }
    for &(b, k) in &pairs {
        let mut h = g.clone();
        let p = if c.id == 68705 {
            change(&mut h, b, Modification::ChangeController(B));
            B
        } else {
            A
        };
        attack(&mut h, b, if p == A { B } else { A });
        assert_eq!(h.stack.len(), 1);
        assert_eq!(h.stack[0].controller, p);
        if c.id == 68702 {
            let ex = h.find_object_by_stable_id(k).unwrap();
            h.move_object_by_effect(ex, Zone::Hand).unwrap();
        }
        pop(&mut h);
        assert!(!h.battlefield.contains(&b));
        let id = h.find_object_by_stable_id(k).unwrap();
        if c.id == 68702 {
            assert_eq!(h.object(id).unwrap().zone, Zone::Hand);
        } else {
            assert!(h.battlefield.contains(&id));
            assert_eq!(h.current_controller(id), Some(p));
            assert!(h.is_tapped(id));
        }
        if c.id == 68704 {
            assert_eq!(h.exile.len(), 1);
        }
    }
}
fn actions(g: &GameState, p: PlayerId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, p).unwrap()
}
fn advance_damage(runner: &mut TurnRunner, g: &mut GameState) {
    let mut q = TriggerQueue::new();
    for _ in 0..12 {
        match runner.advance(g, &mut q).unwrap() {
            ironsmith::TurnAction::Continue => {}
            ironsmith::TurnAction::RunPriority => return,
            _ => panic!("unexpected combat choice"),
        }
    }
    panic!("no combat damage priority");
}
fn zareth(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(
        &body()
            .subtypes(vec![Subtype::Rogue])
            .power_toughness(PowerToughness::fixed(1, 2))
            .build(),
        A,
        BF,
    );
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let key = g.object(id).unwrap().stable_id;
    let mut combat = CombatState::default();
    let target = if c.id == 76660 {
        let w = CardDefinitionBuilder::new(CardId::new(), "Walker")
            .card_types(vec![CardType::Planeswalker])
            .loyalty(5)
            .build();
        AttackTarget::Planeswalker(g.create_object_from_definition(&w, B, BF))
    } else {
        AttackTarget::Player(B)
    };
    combat.attackers.push(AttackerInfo {
        creature: x,
        target,
    });
    g.tap(x);
    g.remove_summoning_sickness(x);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.combat = Some(combat);
    fund(&mut g, "2ub");
    let action = |g: &GameState| {
        actions(g, A)
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
    };
    assert!(action(&g).is_none());
    g.turn.step = Some(Step::DeclareBlockers);
    g.combat.as_mut().unwrap().block_declaration_complete = true;
    assert!(action(&g).is_some());
    for step in if c.id == 76661 {
        vec![Step::DeclareBlockers, Step::CombatDamage, Step::EndCombat]
    } else if c.id == 76657 {
        vec![Step::CombatDamage]
    } else {
        vec![Step::DeclareBlockers]
    } {
        let mut h = g.clone();
        let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::DeclareBlockersPriority);
        *runner.combat_mut() = h.combat.clone().unwrap();
        h.turn.step = Some(step);
        if step != Step::DeclareBlockers {
            if c.id == 76657 {
                // Keep the first strike snapshot across both damage steps.
                h.turn.step = Some(Step::DeclareBlockers);
                h.add_counters(x, CounterType::FirstStrike, 1);
                advance_damage(&mut runner, &mut h);
                fund(&mut h, "2ub");
            } else {
                let combat = h.combat.clone().unwrap();
                ironsmith::execute_combat_damage_step(&mut h, &combat, false);
            }
            assert_eq!(h.player(B).unwrap().life, 19);
        }
        let a = action(&h).unwrap();
        act(&mut h, A, a, &mut Pick::default()).unwrap();
        assert_eq!(h.player(A).unwrap().hand.len(), 2);
        assert!(h.player(A).unwrap().hand.contains(&id));
        if c.id == 76659 {
            assert!(h.hand_card_has_active_reveal(id));
        }
        if c.id == 76656 {
            let left = h.move_object_by_effect(id, EX).unwrap();
            pop(&mut h);
            assert!(h.exile.contains(&left));
            assert_eq!(h.player(A).unwrap().hand.len(), 1);
            assert!(h.combat.as_ref().unwrap().attackers.is_empty());
            continue;
        }
        if c.id == 76660 {
            let mut alt = h.clone();
            resolve(
                &mut alt,
                &mut Pick {
                    last: true,
                    ..Default::default()
                },
            );
            let assigned = alt.combat.as_ref().unwrap().attackers[0].target.clone();
            pop(&mut h);
            let other = h.combat.as_ref().unwrap().attackers[0].target.clone();
            assert_ne!(assigned, other);
            assert!([assigned, other].contains(&AttackTarget::Player(B)));
        } else {
            pop(&mut h);
        }
        let new = h.find_object_by_stable_id(key).unwrap();
        assert!(h.battlefield.contains(&new));
        assert!(h.is_tapped(new));
        assert!(!h.creature_attacked_this_turn(new));
        let combat = h.combat.clone().unwrap();
        assert_eq!(combat.attackers.len(), 1);
        assert_eq!(combat.attackers[0].creature, new);
        if c.id != 76660 {
            assert_eq!(combat.attackers[0].target, AttackTarget::Player(B));
        }
        if c.id == 76657 {
            h.add_counters(new, CounterType::FirstStrike, 1);
            runner.priority_done();
            advance_damage(&mut runner, &mut h);
            assert_eq!(h.player(B).unwrap().life, 15);
        }
        if c.id == 76661 {
            if step == Step::DeclareBlockers {
                ironsmith::execute_combat_damage_step(&mut h, &combat, false);
                assert_eq!(h.player(B).unwrap().life, 16);
            } else {
                assert_eq!(h.player(B).unwrap().life, 19);
            }
        }
    }
}
fn spell(g: &GameState, p: PlayerId, x: ObjectId) -> Option<LegalAction> {
    actions(g, p)
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
}
fn mill(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Library);
    let k = g.object(x).unwrap().stable_id;
    effect(g, p, Effect::mill(1));
    let id = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(id).unwrap().zone, GY);
    id
}
fn coram(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, BF);
    if matches!(c.id, 13285 | 13290) {
        assert_eq!(g.calculated_power(src), Some(0));
        g.create_object_from_definition(&body().build(), A, GY);
        assert_eq!(g.calculated_power(src), Some(2));
        let big = g.create_object_from_definition(
            &body().power_toughness(PowerToughness::fixed(7, 8)).build(),
            B,
            GY,
        );
        assert_eq!(g.calculated_power(src), Some(7));
        for z in [Zone::Hand, GY, Zone::Library, EX, Zone::Stack] {
            let mut h = g.clone();
            let next = h.move_object_by_effect(src, z).unwrap();
            assert_eq!(h.calculated_power(next), Some(0));
        }
        g.move_object_by_effect(big, EX).unwrap();
        assert_eq!(g.calculated_power(src), Some(2));
        return;
    }
    if c.id == 13286 {
        let x = mill(&mut g, B, &actual("think-twice", "Think Twice"));
        fund(&mut g, "1u");
        g.player_mut(B)
            .unwrap()
            .mana_pool
            .add(ironsmith::ManaSymbol::Blue, 3);
        g.turn.priority_player = Some(A);
        let mut h = g.clone();
        h.turn.priority_player = Some(B);
        let b = spell(&h, B, x).unwrap();
        act(&mut h, B, b, &mut First).unwrap();
        h.turn.priority_player = Some(A);
        assert!(spell(&h, A, x).is_none());
        let a = spell(&g, A, x).unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        g.turn.priority_player = Some(B);
        assert!(spell(&g, B, x).is_none());
        return;
    }
    if c.id == 13289 {
        let x = mill(&mut g, B, &actual("altar-s-reap", "Altar's Reap"));
        for _ in 0..2 {
            g.create_object_from_definition(&body().build(), A, Zone::Library);
        }
        fund(&mut g, "1b");
        let a = spell(&g, A, x).unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        assert!(!g.battlefield.contains(&src));
        assert_eq!(g.stack.len(), 1);
        pop(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 2);
        return;
    }
    let x = mill(&mut g, B, &body().build());
    let other = mill(&mut g, A, &body().build());
    if c.id == 13291 {
        let land = mill(&mut g, B, &actual("forest", "Forest"));
        let play = LegalAction::PlayLand { land_id: land };
        assert!(actions(&g, A).contains(&play));
        assert!(spell(&g, A, x).is_none());
        fund(&mut g, "2");
        assert!(spell(&g, A, x).is_some());
        let mut combat = g.clone();
        combat.turn.phase = Phase::Combat;
        combat.turn.step = Some(Step::DeclareAttackers);
        assert!(!actions(&combat, A).contains(&play));
        assert!(spell(&combat, A, x).is_none());
        act(&mut g, A, play, &mut First).unwrap();
        g.turn.priority_player = Some(A);
    } else if c.id == 13287 {
        let flash = g.create_object_from_definition(&actual("think-twice", "Think Twice"), A, GY);
        g.create_object_from_definition(&body().build(), A, Zone::Library);
        fund(&mut g, "2u");
        let a = spell(&g, A, flash).unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        pop(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        g.turn.priority_player = Some(A);
        fund(&mut g, "2");
    } else {
        fund(&mut g, "2");
    }
    let a = spell(&g, A, x).unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    pop(&mut g);
    g.turn.priority_player = Some(A);
    fund(&mut g, "2");
    assert!(spell(&g, A, other).is_none());
    if c.id == 13288 {
        let away = g.move_object_by_effect(src, EX).unwrap();
        let fresh = g.move_object_by_effect(away, BF).unwrap();
        assert_ne!(src, fresh);
        let b = spell(&g, A, other).unwrap();
        act(&mut g, A, b, &mut First).unwrap();
        pop(&mut g);
        assert_eq!(g.battlefield.len(), 3);
    }
}
fn mage(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, BF);
    for _ in 0..2 {
        printed(&mut g, src, 0, None);
    }
    if c.id == 19050 {
        let x = token(&mut g, B);
        die(&mut g, x);
        assert!(g.stack.is_empty());
    }
    for _ in 0..2 {
        g.create_object_from_definition(&body().build(), B, Zone::Library);
    }
    printed(&mut g, src, 1, Some(Target::Player(B)));
    queue(&mut g);
    assert_eq!(g.stack.len(), 4);
    assert_eq!(g.player(B).unwrap().life, 20);
    all(&mut g);
    assert_eq!(g.player(B).unwrap().life, 16);
}
fn rescue(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "Sacrifice", 2, 3);
    let y = g.create_object_from_definition(&body().build(), A, GY);
    let keys = [x, y].map(|id| g.object(id).unwrap().stable_id);
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    fund(&mut g, "4b");
    let a = spell(&g, A, id).unwrap();
    act(
        &mut g,
        A,
        a,
        &mut Pick {
            target: Some(Target::Object(y)),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
    pop(&mut g);
    g.turn.turn_number += 2;
    phase(&mut g, true);
    assert_eq!(g.stack.len(), 1);
    for n in 0..3 {
        let mut h = g.clone();
        if n < 2 {
            let out = h.find_object_by_stable_id(keys[n]).unwrap();
            h.move_object_by_effect(out, EX).unwrap();
        }
        pop(&mut h);
        for (i, k) in keys.iter().enumerate() {
            let id = h.find_object_by_stable_id(*k).unwrap();
            assert_eq!(h.object(id).unwrap().zone, if n == i { EX } else { BF });
        }
    }
}
fn reborn(c: &Case) {
    if matches!(c.id, 52915..=52917) {
        let mut g = game();
        let x = g.create_object_from_definition(&body().build(), B, BF);
        let k = g.object(x).unwrap().stable_id;
        g.stage_initial_controller_for_assembly(x, A);
        g.add_counters(x, PLUS, 2);
        cast(&mut g, &c.def, Some(Target::Object(x)));
        assert!(g.battlefield.contains(&x));
        assert!(g.stack.is_empty());
        let mut h = g.clone();
        h.move_object_by_effect(x, EX).unwrap();
        assert!(gather(&mut h).entries.is_empty());
        die(&mut g, x);
        assert_eq!(g.stack.len(), 1);
        assert!(g.stack[0].targets.is_empty());
        let grave = g.find_object_by_stable_id(k).unwrap();
        let late = g.create_object_from_definition(&body().build(), B, GY);
        let selected = if c.id == 52916 { late } else { grave };
        let selected_key = g.object(selected).unwrap().stable_id;
        let mut dm = Pick {
            object: Some(selected),
            ..Default::default()
        };
        resolve(&mut g, &mut dm);
        assert_eq!(dm.chooser, Some(A));
        let back = g.find_object_by_stable_id(selected_key).unwrap();
        assert_eq!(g.current_controller(back), Some(B));
        assert_ne!(x, back);
        assert_eq!(g.counter_count(back, PLUS), 0);
        return;
    }
    for variant in [false, true] {
        let mut g = game();
        let d = body()
            .color_indicator(ColorSet::RED.union(ColorSet::WHITE))
            .power_toughness(PowerToughness::fixed(1, 3))
            .build();
        let x = g.create_object_from_definition(&d, A, BF);
        let key = g.object(x).unwrap().stable_id;
        let prior = c.id == 58633 && variant;
        if prior {
            die(&mut g, x);
        }
        let src = g.create_object_from_definition(&c.def, A, BF);
        if !prior {
            die(&mut g, x);
            assert_eq!(g.stack.len(), 1);
            pop(&mut g);
        }
        if variant && matches!(c.id, 53925 | 58632) {
            let away = g.move_object_by_effect(src, EX).unwrap();
            if c.id == 58632 {
                g.move_object_by_effect(away, BF).unwrap();
            }
        }
        end(&mut g);
        if variant && c.id == 53926 {
            let old = g.find_object_by_stable_id(key).unwrap();
            let ex = g.move_object_by_effect(old, EX).unwrap();
            g.move_object_by_effect(ex, GY).unwrap();
        }
        all(&mut g);
        let expected = if variant && c.id != 53925 {
            GY
        } else if c.id <= 53926 {
            Zone::Hand
        } else {
            BF
        };
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            expected
        );
    }
}
fn delayed(c: &Case) {
    let mut g = game();
    match c.id {
        32286 | 32287 | 63599 => {
            let sudden = c.id == 63599;
            let x = g.create_object_from_definition(
                &body().build(),
                if sudden { B } else { A },
                if sudden { BF } else { Zone::Hand },
            );
            let key = g.object(x).unwrap().stable_id;
            g.create_object_from_definition(&body().build(), A, Zone::Library);
            if c.id == 32287 {
                end(&mut g);
                assert!(g.stack.is_empty());
            }
            cast(&mut g, &c.def, sudden.then_some(Target::Player(B)));
            assert!(g.stack.is_empty());
            assert_eq!(g.exile.len(), 1);
            if c.id == 32287 {
                assert!(g.player(A).unwrap().hand.is_empty());
                g.next_turn();
            }
            end(&mut g);
            assert_eq!(g.stack.len(), 1);
            if c.id != 32287 {
                let mut h = g.clone();
                counter(&mut h);
                h.next_turn();
                end(&mut h);
                assert!(h.stack.is_empty());
                assert_eq!(
                    h.object(h.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    EX
                );
            }
            pop(&mut g);
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                if sudden { BF } else { Zone::Hand }
            );
            if !sudden {
                assert_eq!(g.player(A).unwrap().hand.len(), 2);
            }
        }
        62654 => {
            let src = g.create_object_from_definition(&c.def, A, BF);
            let k = g.object(src).unwrap().stable_id;
            end(&mut g);
            printed(&mut g, src, 0, None);
            assert_eq!(g.exile.len(), 1);
            assert!(g.stack.is_empty());
            g.next_turn();
            end(&mut g);
            assert_eq!(g.stack.len(), 1);
            pop(&mut g);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        _ => {
            let d = body().supertypes(vec![Supertype::Legendary]).build();
            let x = g.create_object_from_definition(
                &d,
                A,
                if c.id == 929 { Zone::Library } else { GY },
            );
            let key = g.object(x).unwrap().stable_id;
            match c.id {
                929 => {
                    let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
                    g.push_to_stack(StackEntry::new(src, A));
                    resolve(
                        &mut g,
                        &mut Pick {
                            object: Some(x),
                            ..Default::default()
                        },
                    );
                }
                28161 => cast(&mut g, &c.def, Some(Target::Object(x))),
                _ => {
                    let src = g.create_object_from_definition(&c.def, A, BF);
                    printed(&mut g, src, 1, Some(Target::Object(x)));
                }
            }
            let id = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&id));
            for gone in [false, true] {
                let mut h = g.clone();
                if gone && c.id != 15557 {
                    h.move_object_by_effect(id, GY).unwrap();
                }
                end(&mut h);
                if gone && c.id == 15557 {
                    assert_eq!(h.stack.len(), 1);
                    let out = h.move_object_by_effect(id, EX).unwrap();
                    h.move_object_by_effect(out, BF).unwrap();
                }
                all(&mut h);
                let z = if gone {
                    if c.id == 15557 { BF } else { GY }
                } else if c.id == 929 {
                    Zone::Hand
                } else {
                    EX
                };
                assert_eq!(
                    h.object(h.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    z
                );
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "betrayal" => betrayal(c),
        "aura" => aura(c),
        "kheru" => kheru(c),
        "bat" => bat(c),
        "zareth" => zareth(c),
        "coram" => coram(c),
        "end" => delayed(c),
        "reborn" => reborn(c),
        "mage" => mage(c),
        "rescue" => rescue(c),
        _ => unreachable!(),
    }
}
