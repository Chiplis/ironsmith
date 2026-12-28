//! Reassigning a target and creating a copy are distinct from casting a spell.
//! Check the announced target, the queued triggers and the original stack entry.
use super::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    Ability, AbilityKind, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ObjectFilter,
    PlayerFilter, StackEntry, StaticAbility, Target, TriggerQueue,
    cost::TotalCost,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    effect::EffectId,
    effects::RetargetStackObjectEffect,
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Pick(Vec<Target>, bool);
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if !self.0.is_empty()
            && c.requirements.len() == self.0.len()
            && c.requirements
                .iter()
                .zip(&self.0)
                .all(|(r, t)| r.legal_targets.contains(t))
        {
            return std::mem::take(&mut self.0);
        }
        First.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.1 && c.can_accept
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn ability(g: &mut GameState, src: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(src, A, vec![e]));
    resolve(g);
}
fn drain(g: &mut GameState, dm: &mut impl DecisionMaker) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn real(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn body() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 7))
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&body().build(), p, Zone::Battlefield)
}
fn seed(g: &mut GameState) {
    for _ in 0..6 {
        g.create_object_from_definition(&body().build(), A, Zone::Library);
    }
}
fn observer(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, Zone::Battlefield)
}
fn spell(e: Vec<Effect>) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Probe")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(0))
        .with_spell_effect(e)
        .build()
}
fn spec(t: Target, i: usize) -> ChooseSpec {
    ChooseSpec::target(match t {
        O(_) => ChooseSpec::Object(if i == 0 {
            ObjectFilter::creature()
        } else {
            ObjectFilter::creature().without_type(CardType::Land)
        }),
        P(_) => ChooseSpec::Player(PlayerFilter::Any),
    })
}
fn instruction(s: ChooseSpec) -> Effect {
    if matches!(s.base(), ChooseSpec::Player(_)) {
        Effect::gain_life_player(1, s)
    } else {
        Effect::tap(s)
    }
}
fn cast(g: &mut GameState, p: PlayerId, d: &CardDefinition, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Hand);
    g.turn.priority_player = Some(p);
    let a = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
        .unwrap();
    let i = g.stack.len();
    let mut dm = Pick(ts.clone(), true);
    super::myriad::act(g, p, a, &mut dm).unwrap();
    drain(g, &mut dm);
    assert_eq!(g.stack[i].targets, ts);
    g.stack[i].object_id
}
fn cast_probe(g: &mut GameState, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let mut e: Vec<_> = ts
        .iter()
        .enumerate()
        .map(|(i, &t)| instruction(spec(t, i)))
        .collect();
    e.push(Effect::gain_life(2));
    cast(g, p, &spell(e), ts)
}
fn activate(g: &mut GameState, p: PlayerId, ts: Vec<Target>) {
    let choices: Vec<_> = ts.iter().enumerate().map(|(i, &t)| spec(t, i)).collect();
    let mut a = Ability::activated(
        TotalCost::free(),
        choices.iter().cloned().map(instruction).collect::<Vec<_>>(),
    );
    if let AbilityKind::Activated(t) = &mut a.kind {
        t.choices = choices;
    }
    let d = CardDefinitionBuilder::new(CardId::new(), "Activation")
        .card_types(vec![CardType::Artifact])
        .with_ability(a)
        .build();
    let src = g.create_object_from_definition(&d, p, Zone::Battlefield);
    g.turn.priority_player = Some(p);
    let mut pick = Pick(ts.clone(), true);
    super::myriad::act(
        g,
        p,
        LegalAction::ActivateAbility {
            source: src,
            ability_index: 0,
        },
        &mut pick,
    )
    .unwrap();
    drain(g, &mut pick);
    assert_eq!(g.stack[0].targets, ts);
}
fn change(g: &mut GameState, src: ObjectId, new: Target, copy: bool) {
    let spell = g.stack[0].target_id();
    let e = if copy {
        vec![
            Effect::with_id(
                0,
                Effect::copy_spell_n(ChooseSpec::SpecificObject(spell), 1),
            ),
            Effect::may_choose_new_targets(EffectId(0)),
        ]
    } else {
        vec![Effect::new(
            RetargetStackObjectEffect::new(ChooseSpec::SpecificObject(spell)).require_change(),
        )]
    };
    g.push_to_stack(StackEntry::ability(src, A, e));
    resolve_stack_entry_with(g, &mut Pick(vec![new], true))
        .unwrap()
        .expect_complete();
    assert_eq!(
        g.stack[if copy { g.stack.len() - 1 } else { 0 }].targets,
        [new]
    );
    drain(g, &mut First);
}
fn raw(g: &mut GameState, p: PlayerId, t: Target, is_ability: bool, src: ObjectId) {
    let choice = spec(t, 0);
    let e = instruction(choice.clone());
    let mut entry = if is_ability {
        StackEntry::ability(src, p, vec![e])
    } else {
        let id = g.create_object_from_definition(&spell(vec![e]), p, Zone::Stack);
        StackEntry::new(id, p)
    };
    entry.targets = vec![t];
    entry
        .target_assignments
        .push(ironsmith::game_state::TargetAssignment {
            spec: choice,
            range: 0..1,
        });
    g.push_to_stack(entry);
}
fn retarget(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        let src = observer(&mut g, c);
        let old = unit(&mut g, A);
        let foe = unit(&mut g, B);
        seed(&mut g);
        let mouse = body().subtypes(vec![ironsmith::Subtype::Mouse]).build();
        let early = g.create_object_from_definition(&mouse, A, Zone::Battlefield);
        let base = (
            g.calculated_power(src).unwrap(),
            g.calculated_toughness(src).unwrap(),
        );
        for i in 0..2 {
            let copy = c.id == 2393;
            if matches!(c.id, 30232 | 44997 | 57363) {
                if alt {
                    activate(&mut g, A, vec![O(old)]);
                } else {
                    cast_probe(&mut g, A, vec![O(old)]);
                }
            } else {
                raw(&mut g, A, O(old), alt && !copy, old);
            }
            assert_eq!(g.stack.len(), 1);
            change(&mut g, old, O(src), copy);
            let before = 1 + usize::from(copy);
            assert_eq!(
                g.stack.len(),
                before + usize::from(i == 0),
                "retarget number {i}, ability={alt}"
            );
            if i == 0 {
                assert_eq!(g.stack.last().unwrap().object_id, src);
                resolve(&mut g);
                match c.id {
                    2392 | 2393 | 30232 | 57363 => assert_eq!(g.counter_count(src, PLUS), 1),
                    24527 | 24528 => {
                        assert_eq!(g.calculated_power(src), Some(base.0 + 1));
                        assert_eq!(g.calculated_power(early), Some(2));
                        let late = g.create_object_from_definition(&mouse, A, Zone::Battlefield);
                        assert_eq!(g.calculated_power(late), Some(1));
                    }
                    44997 => assert_eq!(g.calculated_toughness(src), Some(base.1 + 2)),
                    43771 => assert!(g.is_tapped(foe)),
                    20262 => assert_eq!(g.exile.len(), 1),
                    _ => {}
                }
            }
            while !g.stack.is_empty() {
                resolve(&mut g);
            }
        }
    }
}
fn multiple(c: &Case) {
    let mixed = matches!(c.id, 15233 | 38486 | 52313 | 71550 | 71551);
    for i in 0..if mixed { 3 } else { 2 } {
        let mut g = game();
        let src = observer(&mut g, c);
        let who = if c.id == 15233 { B } else { A };
        let x = unit(&mut g, who);
        let y = unit(&mut g, who);
        unit(&mut g, B);
        seed(&mut g);
        if c.id == 20049 {
            for z in [x, y] {
                g.add_counters(z, PLUS, 1).unwrap();
            }
        }
        let ts = match i {
            0 => vec![O(x), O(x)],
            1 => vec![O(x), O(y)],
            _ => vec![P(who), O(x)],
        };
        cast_probe(&mut g, if who == A { B } else { A }, ts);
        let n = if i == 0 || c.id == 15233 { 1 } else { 2 };
        assert_eq!(g.stack.len(), n + 1, "distinct targets, case {i}");
        assert!(
            g.stack[1..]
                .iter()
                .all(|e| e.is_ability && e.object_id == src)
        );
        for _ in 0..n {
            resolve(&mut g);
        }
        if matches!(c.id, 5536 | 20049 | 38486 | 52313) {
            assert_eq!(g.player(A).unwrap().hand.len(), n);
        }
        if c.id == 15233 {
            assert_eq!(g.counter_count(src, PLUS), 1);
        }
    }
}
fn power(c: &Case) {
    for drop_early in [false, true] {
        let mut g = game();
        let src = observer(&mut g, c);
        let x = creature(&mut g, "Power", 4, 8);
        let a = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(t) => Some(t),
                _ => None,
            })
            .unwrap();
        let legal = |g: &GameState| {
            ironsmith::compute_legal_targets(g, &a.choices[0], A, Some(src)).contains(&O(x))
        };
        assert!(!legal(&g));
        g.add_counters(x, PLUS, 1).unwrap();
        assert!(legal(&g));
        let mut entry = StackEntry::ability(src, A, a.effects.clone()).with_targets(vec![O(x)]);
        entry
            .target_assignments
            .push(ironsmith::game_state::TargetAssignment {
                spec: a.choices[0].clone(),
                range: 0..1,
            });
        g.push_to_stack(entry);
        let lower = |g: &mut GameState| {
            g.remove_counters(x, PLUS, 1, Some(src), Some(A)).unwrap();
            assert!(!legal(g));
        };
        if drop_early {
            lower(&mut g);
        }
        resolve(&mut g);
        if !drop_early {
            lower(&mut g);
        }
        if c.id == 27849 {
            ability(
                &mut g,
                src,
                Effect::deal_damage(2, ChooseSpec::SpecificObject(x)),
            );
            assert_eq!(g.damage_on(x), if drop_early { 2 } else { 0 });
        } else {
            let keyword = match c.id {
                7352 => StaticAbility::haste(),
                43715 => StaticAbility::trample(),
                51729 => StaticAbility::first_strike(),
                _ => StaticAbility::indestructible(),
            };
            assert_eq!(g.object_has_ability(x, &keyword), !drop_early);
        }
    }
}
fn host(c: &Case) {
    for mode in 0..if c.id == 14466 { 3 } else { 1 } {
        let mut g = game();
        let x = unit(&mut g, A);
        let d = body()
            .with_ability(Ability::static_ability(StaticAbility::protection(
                ironsmith::ability::ProtectionFrom::CardType(CardType::Artifact),
            )))
            .build();
        let y = g.create_object_from_definition(&d, B, Zone::Battlefield);
        let src = observer(&mut g, c);
        let key = g.object(src).unwrap().stable_id;
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
        g.refresh_continuous_state().unwrap();
        if matches!(c.id, 39219 | 39220) {
            let spell = spell(vec![Effect::tap(spec(O(x), 0))]);
            let id = g.create_object_from_definition(&spell, B, Zone::Hand);
            g.turn.priority_player = Some(B);
            let a = ironsmith::compute_legal_actions(&g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
                .unwrap();
            struct Aim(ObjectId, ObjectId);
            impl DecisionMaker for Aim {
                fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                    let t = O(if c.player == B { self.0 } else { self.1 });
                    assert!(c.requirements[0].legal_targets.contains(&t));
                    vec![t]
                }
            }
            let mut aim = Aim(x, y);
            super::myriad::act(&mut g, B, a, &mut aim).unwrap();
            drain(&mut g, &mut aim);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, x);
            resolve(&mut g);
            assert_eq!(g.damage_on(y), 2);
        } else {
            cast_probe(&mut g, B, vec![O(x)]);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, src);
            let xkey = g.object(x).unwrap().stable_id;
            if mode == 1 {
                g.move_object_by_effect(src, Zone::Exile).unwrap();
            }
            if mode == 2 {
                assert!(g.attach_object_to_target(src, AttachmentTarget::Object(y)));
            }
            resolve(&mut g);
            if c.id == 14466 {
                assert_eq!(
                    g.object(g.find_object_by_stable_id(xkey).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Exile
                );
                assert!(g.battlefield.contains(&y));
                ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new())
                    .unwrap();
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    [Zone::Graveyard, Zone::Exile, Zone::Battlefield][mode]
                );
                continue;
            }
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                Zone::Graveyard
            );
        }
        assert!(!g.is_tapped(x));
        resolve(&mut g);
        assert!(g.is_tapped(x));
    }
}
fn first(c: &Case) {
    let swarm = matches!(c.id, 64525 | 64526);
    let fbl = c.name.starts_with("Fblthp");
    for mode in 0..if c.id == 34782 || fbl { 3 } else { 2 } {
        let stopped = mode == 1;
        let mut g = game();
        let src = observer(&mut g, c);
        seed(&mut g);
        let x = if swarm {
            let x = unit(&mut g, A);
            if c.id != 64526 || stopped {
                g.add_counters(x, PLUS, 1).unwrap();
            }
            x
        } else if c.id == 34782 {
            let a = c
                .def
                .abilities
                .iter()
                .filter_map(|a| {
                    if let AbilityKind::Activated(t) = &a.kind {
                        Some(t)
                    } else {
                        None
                    }
                })
                .nth(1)
                .unwrap();
            g.push_to_stack(StackEntry::ability(src, A, a.effects.clone()));
            resolve(&mut g);
            *g.battlefield.iter().find(|&&x| x != src).unwrap()
        } else {
            src
        };
        let key = g.object(x).unwrap().stable_id;
        let mut ts = vec![O(x)];
        let extra = if mode == 2 {
            let y = unit(&mut g, B);
            ts.push(O(y));
            Some(y)
        } else {
            None
        };
        let spell = cast_probe(&mut g, B, ts);
        if c.id == 64526 && !stopped {
            g.add_counters(x, PLUS, 1).unwrap();
            drain(&mut g, &mut First);
            assert_eq!(g.stack.len(), 1);
            continue;
        }
        assert_eq!(g.stack.len(), 2);
        assert!(g.stack[1].is_ability);
        if stopped {
            ability(
                &mut g,
                src,
                Effect::counter(ChooseSpec::SpecificObject(spell)),
            );
            assert_eq!(g.stack.len(), 1);
        }
        resolve(&mut g);
        if swarm {
            assert!(
                g.battlefield
                    .iter()
                    .any(|&t| g.current_has_subtype(t, ironsmith::Subtype::Insect))
            );
        } else if c.id == 74258 {
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        } else if c.id == 34782 {
            assert!(!g.battlefield.contains(&x));
        } else {
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                if fbl { Zone::Library } else { Zone::Hand }
            );
        }
        if !stopped {
            assert_eq!(g.stack[0].object_id, spell);
            resolve(&mut g);
            assert_eq!(
                g.player(B).unwrap().life,
                if swarm || c.id == 74258 || extra.is_some() {
                    22
                } else {
                    20
                }
            );
            if let Some(y) = extra {
                assert!(g.is_tapped(y));
            }
        }
    }
    if matches!(c.id, 23041 | 48621) {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
        let d = spell(vec![Effect::exile(ChooseSpec::target(ChooseSpec::Object(
            ObjectFilter::creature().in_zone(Zone::Graveyard),
        )))]);
        cast(&mut g, B, &d, vec![O(id)]);
        assert_eq!(g.stack.len(), 1);
    }
}
fn gomazoa(c: &Case) {
    for mode in 0..7 {
        let mut g = game();
        let src = observer(&mut g, c);
        g.tap(src);
        let other = unit(&mut g, B);
        match mode {
            0 => {
                cast_probe(&mut g, A, vec![P(A), O(other)]);
            }
            1 => {
                cast_probe(&mut g, B, vec![P(A)]);
            }
            2 => activate(&mut g, B, vec![P(A)]),
            3 => {
                seed(&mut g);
                cast(&mut g, A, &spell(vec![Effect::draw(2)]), vec![]);
            }
            4 | 5 => {
                raw(&mut g, A, P(B), false, other);
                change(&mut g, other, P(A), mode == 5);
            }
            _ => {
                raw(&mut g, A, P(A), false, other);
                let id = g.stack[0].object_id;
                ability(
                    &mut g,
                    other,
                    Effect::copy_spell_n(ChooseSpec::SpecificObject(id), 1),
                );
                drain(&mut g, &mut First);
            }
        }
        let fires = !matches!(mode, 2 | 3);
        let causes = if mode >= 5 { 2 } else { 1 };
        assert_eq!(g.stack.len(), causes + usize::from(fires), "case {mode}");
        assert!(g.is_tapped(src));
        if fires {
            assert_eq!(g.stack.last().unwrap().object_id, src);
            resolve(&mut g);
            assert!(!g.is_tapped(src));
            assert_eq!(g.stack.len(), causes);
        }
    }
}
fn redirect(c: &Case) {
    for mode in 0..5 {
        let mut g = game();
        let a = unit(&mut g, A);
        let b = unit(&mut g, B);
        let ts = match mode {
            0 => vec![O(a), O(b)],
            1 => vec![O(a), O(a)],
            _ => vec![O(a)],
        };
        let s = cast_probe(&mut g, B, ts.clone());
        if mode == 0 {
            g.move_object_by_effect(b, Zone::Exile).unwrap();
        }
        let r = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let req = reqs(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(r), None);
        assert_eq!(req.len(), 1);
        assert_eq!(req[0].legal_targets.contains(&O(s)), mode >= 2);
        if mode < 2 {
            continue;
        }
        let mut response = StackEntry::new(r, A).with_targets(vec![O(s)]);
        response.target_assignments = build_target_assignments(&req, &response.targets, 0).unwrap();
        g.push_to_stack(response);
        assert_eq!(g.stack[0].targets, ts);
        if mode >= 3 {
            g.move_object_by_effect(b, Zone::Exile).unwrap();
        }
        if mode == 4 {
            g.move_object_by_effect(a, Zone::Exile).unwrap();
        }
        resolve_stack_entry_with(&mut g, &mut Pick(vec![O(b)], true))
            .unwrap()
            .expect_complete();
        assert_eq!(g.stack[0].targets, [O(if mode == 2 { b } else { a })]);
    }
}
fn chaos(c: &Case) {
    // 28871 addresses a sole legal target. 28872 tests a changed legal set.
    let variants: &[bool] = if c.id == 28871 {
        &[false]
    } else {
        &[false, true]
    };
    for &more in variants {
        let mut g = game();
        let src = observer(&mut g, c);
        let a = unit(&mut g, A);
        cast_probe(&mut g, A, vec![O(a)]);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].object_id, src);
        let b = if more {
            g.move_object_by_effect(a, Zone::Exile).unwrap();
            unit(&mut g, B)
        } else {
            a
        };
        assert_eq!(g.stack[0].targets, [O(a)]);
        resolve(&mut g);
        assert_eq!(g.stack[0].targets, [O(b)]);
    }
}
fn exchange(c: &Case) {
    let steal = c.id == 942;
    for mode in 0..if steal { 3 } else { 7 } {
        let mut g = game();
        let src = if steal {
            g.create_object_from_definition(&c.def, A, Zone::Hand)
        } else {
            observer(&mut g, c)
        };
        let mut heroic = None;
        let (d, ts, want) = match mode {
            0 | 1 => (
                spell(vec![Effect::gain_life_player(
                    3,
                    ChooseSpec::target(ChooseSpec::Player(PlayerFilter::Opponent)),
                )]),
                vec![P(A)],
                vec![P(B)],
            ),
            2 => {
                let x = unit(&mut g, B);
                let spec = ChooseSpec::target(ChooseSpec::Object(
                    ObjectFilter::creature().controlled_by(PlayerFilter::You),
                ));
                (spell(vec![Effect::tap(spec)]), vec![O(x)], vec![O(x)])
            }
            3 => {
                let x = unit(&mut g, B);
                let hero =
                    g.create_object_from_definition(&real("Favored Hoplite"), A, Zone::Battlefield);
                heroic = Some(hero);
                (
                    spell(vec![Effect::tap(spec(O(x), 0))]),
                    vec![O(x)],
                    vec![O(hero)],
                )
            }
            _ => (spell(vec![Effect::gain_life(2)]), vec![], vec![]),
        };
        let s = cast(&mut g, B, &d, ts.clone());
        let key = g.object(s).unwrap().stable_id;
        if steal {
            let id = g.move_object_by_effect(src, Zone::Stack).unwrap();
            g.push_to_stack(StackEntry::new(id, A).with_targets(vec![O(s)]));
        }
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[0].controller, B);
        if mode == 4 {
            g.move_object_by_effect(src, Zone::Exile).unwrap();
        }
        if mode == 5 {
            ability(&mut g, src, Effect::counter(ChooseSpec::SpecificObject(s)));
        }
        let mut dm = Pick(want.clone(), mode != 1);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        drain(&mut g, &mut First);
        if mode == 5 {
            assert!(g.stack.is_empty());
            assert_eq!(g.current_controller(src), Some(A));
            continue;
        }
        let got = steal || !matches!(mode, 1 | 4);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, s);
        assert_eq!(g.stack[0].controller, if got { A } else { B });
        if !steal && mode != 4 {
            assert_eq!(g.current_controller(src), Some(if got { B } else { A }));
        }
        assert_eq!(g.stack[0].targets, if mode == 1 { ts } else { want });
        if let Some(hero) = heroic {
            assert_eq!(g.counter_count(hero, PLUS), 0);
        }
        resolve(&mut g);
        assert!(
            g.player(B)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
        if mode == 0 {
            assert_eq!(g.player(B).unwrap().life, 23);
        }
        if mode == 6 {
            assert_eq!(g.player(A).unwrap().life, 22);
        }
    }
}
fn vesuvan(c: &Case) {
    // Keep each ruling isolated from the retargeting defect in 72790.
    let modes: &[usize] = match c.id {
        72790 => &[0, 1],
        72791 => &[0, 2],
        72793 => &[0, 4],
        72794 => &[0, 2, 3, 4],
        _ => unreachable!(),
    };
    for &mode in modes {
        let mut g = game();
        let src = observer(&mut g, c);
        let d = body()
            .supertypes(vec![ironsmith::Supertype::Legendary])
            .build();
        let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let y = creature(&mut g, "Other", 3, 5);
        let s = cast_probe(
            &mut g,
            A,
            if mode == 0 {
                vec![O(x), O(y)]
            } else {
                vec![O(x)]
            },
        );
        if mode == 0 {
            assert_eq!(g.stack.len(), 1);
            continue;
        }
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].object_id, src);
        match mode {
            1 => change(&mut g, src, O(y), false),
            2 => {
                g.move_object_by_effect(x, Zone::Exile).unwrap();
            }
            3 => ability(&mut g, src, Effect::counter(ChooseSpec::SpecificObject(s))),
            _ => (),
        }
        resolve(&mut g);
        let token = *g
            .battlefield
            .iter()
            .find(|&&id| g.object(id).unwrap().kind == ironsmith::ObjectKind::Token)
            .unwrap();
        assert_eq!(g.object(token).unwrap().name, "Witness");
        assert!(
            !g.object(token)
                .unwrap()
                .has_supertype(ironsmith::Supertype::Legendary)
        );
        if mode == 4 {
            ability(
                &mut g,
                src,
                Effect::create_token_copy(ChooseSpec::SpecificObject(token)),
            );
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
            assert!(g.battlefield.contains(&x));
            let copies: Vec<_> = g
                .battlefield
                .iter()
                .filter_map(|&id| g.object(id))
                .filter(|o| o.kind == ironsmith::ObjectKind::Token)
                .collect();
            assert_eq!(copies.len(), 2);
            assert!(
                copies
                    .iter()
                    .all(|o| !o.has_supertype(ironsmith::Supertype::Legendary))
            );
        }
    }
}
fn nadu(c: &Case) {
    let mut g = game();
    seed(&mut g);
    let other = unit(&mut g, A);
    if c.id == 44343 {
        cast_probe(&mut g, B, vec![O(other)]);
    }
    let src = observer(&mut g, c);
    if c.id == 44343 {
        drain(&mut g, &mut First);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g);
    }
    if c.id == 44344 {
        let mut d = c.def.clone();
        d.card.supertypes.clear();
        g.create_object_from_definition(&d, A, Zone::Battlefield);
    }
    for round in 0..2 {
        let target = if round == 1 && c.id != 44341 {
            src
        } else {
            other
        };
        let n = if c.id == 44344 { 2 } else { 1 };
        for i in 0..3 {
            let before = g.player(A).unwrap().hand.len();
            cast_probe(&mut g, B, vec![O(target)]);
            let expected = if i < 2 { n } else { 0 };
            assert_eq!(g.stack.len(), expected + 1, "round {round}, target #{i}");
            if c.id == 44342 {
                g.move_object_by_effect(src, Zone::Exile).unwrap();
            }
            while g.stack.len() > 1 {
                resolve(&mut g);
            }
            assert_eq!(g.player(A).unwrap().hand.len(), before + expected);
            resolve(&mut g);
            if c.id == 44342 {
                return;
            }
        }
        if c.id == 44344 {
            break;
        }
        if c.id == 44341 && round == 0 {
            g.move_object_by_effect(src, Zone::Exile).unwrap();
            observer(&mut g, c);
        }
    }
}
fn maze(c: &Case) {
    use ironsmith::{AttackTarget, AttackerInfo, CombatState, Step};
    for mode in 0..3 {
        let mut g = game();
        let src = observer(&mut g, c);
        let x = unit(&mut g, B);
        let land =
            g.create_object_from_definition(&real("Labyrinth of Skophos"), A, Zone::Battlefield);
        g.turn.active_player = B;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(A),
        });
        g.combat = Some(combat);
        super::myriad::fund(&mut g, "4");
        let act = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==land))
            .unwrap();
        super::myriad::act(&mut g, A, act, &mut Pick(vec![O(x)], true)).unwrap();
        drain(&mut g, &mut First);
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].object_id, src);
        if mode == 1 {
            let id = g.stack[0].target_id();
            ability(&mut g, src, Effect::counter(ChooseSpec::SpecificObject(id)));
            assert_eq!(g.stack.len(), 1);
        }
        if mode == 2 {
            g.combat.as_mut().unwrap().attackers.clear();
        }
        let power = g.calculated_power(src).unwrap();
        resolve(&mut g);
        assert_eq!(g.damage_on(x), power as u32);
        assert_eq!(g.damage_on(src), 1);
        if mode == 0 {
            assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 1);
            resolve(&mut g);
            assert!(g.combat.as_ref().unwrap().attackers.is_empty());
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "retarget" => retarget(c),
        "multitarget" => multiple(c),
        "power" => power(c),
        "host" => host(c),
        "first" => first(c),
        "gomazoa" => gomazoa(c),
        "change" => redirect(c),
        "chaos" => chaos(c),
        "exchange" => exchange(c),
        "vesuvan" => vesuvan(c),
        "nadu" => nadu(c),
        "maze" => maze(c),
        "agrus" => {
            for p in [A, B] {
                for many in [false, true] {
                    let mut g = game();
                    let src = observer(&mut g, c);
                    let x = unit(&mut g, A);
                    activate(
                        &mut g,
                        p,
                        if many {
                            vec![O(src), O(x)]
                        } else {
                            vec![O(src)]
                        },
                    );
                    assert_eq!(g.stack.len(), if many { 1 } else { 2 });
                    if !many {
                        assert_eq!(g.stack[1].object_id, src);
                    }
                }
            }
        }
        "iray" => {
            for remove in [false, true] {
                let mut g = game();
                let src = observer(&mut g, c);
                seed(&mut g);
                let aura = g.create_object_from_definition(&real("Pacifism"), A, Zone::Battlefield);
                let original = if remove { src } else { unit(&mut g, A) };
                assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(original)));
                cast_probe(&mut g, B, vec![P(A)]);
                assert_eq!(g.stack.len(), 2);
                if remove {
                    g.move_object_by_effect(aura, Zone::Graveyard).unwrap();
                } else {
                    assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(src)));
                }
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), if remove { 1 } else { 2 });
            }
        }
        "hero" => {
            for n in [0, 4] {
                let mut g = game();
                let src = observer(&mut g, c);
                if n > 0 {
                    g.add_counters(src, PLUS, n).unwrap();
                }
                let power = g.calculated_power(src).unwrap();
                g.move_object_by_effect(src, Zone::Graveyard).unwrap();
                drain(&mut g, &mut First);
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().life, 20 - power);
            }
        }
        _ => unreachable!(),
    }
}
