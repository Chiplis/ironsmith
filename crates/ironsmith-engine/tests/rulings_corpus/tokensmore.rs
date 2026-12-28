//! The first zone change is observable. Tokens cannot make a second move.
use super::myriad::fund;
use super::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ObjectFilter,
    StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    effects::CreateTokenEffect,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
const BF: Zone = Zone::Battlefield;

struct Accept;
impl DecisionMaker for Accept {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if c.requirements.len() == 1 && c.requirements[0].legal_targets.contains(&P(B)) {
            vec![P(B)]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn body(p: i32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Specimen")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .subtypes(vec![Subtype::Golem])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(p, p))
}
fn add(g: &mut GameState, p: PlayerId, token: bool, d: &CardDefinition) -> ObjectId {
    if token {
        g.create_token_object_from_definition(d, p, BF)
    } else {
        g.create_object_from_definition(d, p, BF)
    }
}
fn fresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap()
}
fn pop(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Accept)
        .unwrap()
        .expect_complete();
    fresh(g)
}
fn sba(g: &mut GameState) {
    for _ in 0..8 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut Accept).unwrap() {
            fresh(g);
            return;
        }
    }
    panic!("unstable battlefield")
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut Accept).unwrap()
}
fn end(g: &mut GameState) {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut Accept).unwrap();
    while !g.stack.is_empty() {
        pop(g);
        sba(g)
    }
}
fn perform(g: &mut GameState, e: Effect) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, A, vec![e]));
    pop(g)
}
fn spell(g: &mut GameState, c: &Case, m: Option<Vec<usize>>, ts: Vec<Target>) {
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let r = requirements(
        g,
        c.def.spell_effect.as_ref().unwrap(),
        A,
        Some(s),
        m.as_deref(),
    );
    let mut e = StackEntry::new(s, A).with_chosen_modes(m);
    e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e)
}
fn ability(g: &mut GameState, s: ObjectId, activated: bool, n: usize, ts: Vec<Target>) {
    fresh(g);
    let (idx, p) = g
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
        .unwrap();
    let r = requirements(g, &p, A, Some(s), None);
    let o = g.object(s).unwrap();
    let mut e = StackEntry::ability(s, A, p)
        .with_ability_index(idx)
        .with_source_info(o.stable_id, o.name.to_string());
    e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e)
}
fn moves(c: &Case) {
    for token in [false, true] {
        let mut g = game();
        let d = body(3).build();
        let x = add(&mut g, A, token, if c.id == 6974 { &c.def } else { &d });
        let k = g.object(x).unwrap().stable_id;
        for _ in 0..3 {
            g.create_object_from_definition(&d, A, Zone::Library);
        }
        let mut farm = None;
        match c.id {
            226 | 20701 | 39485 | 47376 | 52964 | 71526 => spell(&mut g, c, None, vec![O(x)]),
            29660 => {
                let a = add(&mut g, B, false, &body(2).indestructible().build());
                let ak = g.object(a).unwrap().stable_id;
                spell(&mut g, c, None, vec![]);
                pop(&mut g);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(ak).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Library
                );
            }
            48519 => spell(&mut g, c, Some(vec![usize::from(!token)]), vec![]),
            57870 => spell(&mut g, c, Some(vec![1]), vec![O(x)]),
            6974 => ability(&mut g, x, false, 0, vec![]),
            _ => {
                let s = add(&mut g, A, false, &c.def);
                let (activated, n) = match c.id {
                    45791 => {
                        farm = Some(s);
                        (true, 1)
                    }
                    60868 => (true, 2),
                    _ => (false, 0),
                };
                ability(&mut g, s, activated, n, vec![O(x)])
            }
        }
        if c.id != 29660 {
            pop(&mut g)
        }
        let zone = match c.id {
            5330 | 48519 => Zone::Hand,
            6974 | 20701 | 29660 | 47376 | 71526 => Zone::Library,
            60868 if token => Zone::Graveyard,
            57870 | 60868 | 64681 if !token => BF,
            _ => Zone::Exile,
        };
        let id = g
            .find_object_by_stable_id(k)
            .expect("first move must precede state-based actions");
        assert_ne!(id, x);
        assert_eq!(g.object(id).unwrap().zone, zone);
        if c.id == 29660 {
            assert_eq!(g.player(A).unwrap().library.first(), Some(&id))
        }
        if c.id == 47376 {
            assert_eq!(g.player(A).unwrap().library[2], id);
            assert_eq!(g.player(A).unwrap().life, 23)
        }
        sba(&mut g);
        assert_eq!(g.find_object_by_stable_id(k).is_none(), token);
        if matches!(c.id, 226 | 52964 | 1258) {
            fund(&mut g, "2");
            let allowed = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id));
            assert_eq!(allowed, !token)
        }
        if let Some(s) = farm {
            ability(&mut g, s, true, 2, vec![]);
            // Model the source leaving as part of the activation cost.
            g.move_object_by_effect(s, Zone::Graveyard).unwrap();
            pop(&mut g);
            sba(&mut g)
        }
        if matches!(c.id, 39485 | 5330 | 54720) {
            end(&mut g)
        }
        if matches!(c.id, 39485 | 45791 | 54720) {
            assert_eq!(
                g.battlefield
                    .iter()
                    .any(|&i| g.object(i).unwrap().stable_id == k),
                !token
            )
        }
        if c.id == 5330 {
            assert_eq!(g.player(A).unwrap().hand.len(), if token { 1 } else { 2 })
        }
    }
}
fn death(c: &Case) {
    for token in [false, true] {
        let mut g = game();
        let d = body(2).build();
        let owner = if matches!(c.id, 1051 | 67025 | 70054) {
            B
        } else {
            A
        };
        let x = add(&mut g, owner, token, &d);
        let k = g.object(x).unwrap().stable_id;
        if c.id == 30498 {
            spell(&mut g, c, None, vec![]);
            pop(&mut g);
            assert_eq!(g.player(A).unwrap().life, 16);
            sba(&mut g);
            assert_eq!(g.find_object_by_stable_id(k).is_none(), token);
            continue;
        }
        let s = g.create_object_from_definition(c.faces.last().unwrap(), A, BF);
        fresh(&mut g);
        if matches!(c.id, 16516 | 29720 | 71380) {
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
            fresh(&mut g)
        }
        if c.id == 536 {
            ability(&mut g, s, true, 0, vec![O(x)]);
            pop(&mut g)
        }
        if matches!(c.id, 1051 | 70054) {
            ability(&mut g, s, false, 0, vec![O(x)]);
            pop(&mut g);
            assert_eq!(
                g.player(B).unwrap().life,
                if c.id == 1051 { 17 } else { 19 }
            )
        } else {
            perform(&mut g, Effect::destroy(ChooseSpec::SpecificObject(x)))
        }
        assert_eq!(
            g.object(g.find_object_by_stable_id(k).unwrap())
                .unwrap()
                .zone,
            Zone::Graveyard
        );
        sba(&mut g);
        assert_eq!(g.find_object_by_stable_id(k).is_none(), token);
        match c.id {
            1051 | 70054 => {}
            _ => {
                drain(&mut g);
                if c.id == 67025 && token {
                    assert!(g.stack.is_empty());
                    continue;
                }
                assert_eq!(g.stack.len(), 1);
                pop(&mut g);
                match c.id {
                    536 | 16516 | 29720 | 71380 => {
                        if token {
                            assert!(g.find_object_by_stable_id(k).is_none())
                        } else {
                            let id = g.find_object_by_stable_id(k).unwrap();
                            assert_eq!(
                                g.object(id).unwrap().zone,
                                if matches!(c.id, 16516 | 29720) {
                                    Zone::Hand
                                } else {
                                    BF
                                }
                            )
                        }
                    }
                    67025 => assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), 1),
                    _ => unreachable!(),
                }
            }
        }
    }
}
fn extra(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, false, &c.def);
    fresh(&mut g);
    let ty = match c.id {
        11099 => Subtype::Squirrel,
        17607 => Subtype::Angel,
        17869 => Subtype::Mutagen,
        48442 => Subtype::Food,
        51185 => Subtype::Soldier,
        51355 => Subtype::Frog,
        63314 => Subtype::Thopter,
        75993 => Subtype::Map,
        _ => unreachable!(),
    };
    let d = body(2).token().deathtouch().build();
    let e = CreateTokenEffect::you(d, 1)
        .tapped()
        .exile_at_next_end_step();
    g.push_to_stack(StackEntry::ability(s, A, vec![Effect::new(e)]));
    pop(&mut g);
    assert_eq!(g.battlefield.len(), if c.id == 17607 { 2 } else { 3 });
    let mut added = 0;
    for &i in &g.battlefield {
        if i == s {
            continue;
        }
        assert!(g.is_tapped(i));
        let original = g.current_has_subtype(i, Subtype::Golem);
        assert_eq!(
            g.object_has_ability(i, &StaticAbility::deathtouch()),
            original
        );
        if !original {
            added += 1;
            assert!(g.current_has_subtype(i, ty));
            if c.id == 17607 {
                assert_eq!(
                    (g.current_power(i), g.current_toughness(i)),
                    (Some(4), Some(4))
                );
                assert!(g.object_has_ability(i, &StaticAbility::flying()));
                assert!(g.object_has_ability(i, &StaticAbility::vigilance()))
            }
        }
    }
    assert_eq!(added, 1);
    end(&mut g);
    assert_eq!(g.battlefield.len(), 1);
    assert!(g.battlefield.contains(&s))
}
fn observer(g: &mut GameState) -> ObjectId {
    let t = Trigger::enters_battlefield_one_or_more(ObjectFilter::default().token(), None);
    let d = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(t, vec![Effect::gain_life(1)])
        .build();
    add(g, A, false, &d)
}
fn bounce(c: &Case) {
    for token in [true, false] {
        let mut g = game();
        let s = add(&mut g, A, false, &c.def);
        let x = add(&mut g, A, token, &body(1).build());
        let k = g.object(x).unwrap().stable_id;
        g.create_object_from_definition(&body(1).build(), A, Zone::Library);
        fund(&mut g, "1");
        fresh(&mut g);
        g.move_object_by_effect(x, Zone::Hand).unwrap();
        assert!(
            g.player(A)
                .unwrap()
                .hand
                .contains(&g.find_object_by_stable_id(k).unwrap())
        );
        sba(&mut g);
        assert_eq!(g.find_object_by_stable_id(k).is_none(), token);
        drain(&mut g);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, s);
        pop(&mut g);
        if c.id == 4716 {
            assert_eq!(g.player(A).unwrap().hand.len(), 1 + usize::from(!token));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0)
        } else {
            assert!(
                g.battlefield
                    .iter()
                    .any(|&i| g.current_has_subtype(i, Subtype::Soldier))
            )
        }
    }
}
fn batch(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, false, &c.def);
    let w = observer(&mut g);
    fresh(&mut g);
    if c.id == 76163 {
        perform(&mut g, Effect::destroy(ChooseSpec::SpecificObject(s)));
        drain(&mut g);
        assert_eq!(g.stack.len(), 1);
        pop(&mut g);
    } else {
        let e = CreateTokenEffect::you(body(2).token().deathtouch().build(), 1)
            .exile_at_next_end_step();
        g.push_to_stack(StackEntry::ability(s, A, vec![Effect::new(e)]));
        pop(&mut g)
    }
    let ids: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&i| g.current_is_creature(i))
        .collect();
    assert_eq!(ids.len(), 2);
    let mut dt = 0;
    for &i in &ids {
        let p = if c.id == 76163 { 3 } else { 2 };
        assert_eq!(
            (g.current_power(i), g.current_toughness(i)),
            (Some(p), Some(p))
        );
        dt += usize::from(g.object_has_ability(i, &StaticAbility::deathtouch()));
    }
    assert_eq!(dt, if c.id == 76163 { 1 } else { 2 });
    drain(&mut g);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].object_id, w);
    pop(&mut g);
    if c.id == 2555 {
        end(&mut g);
        assert!(ids.iter().all(|i| !g.battlefield.contains(i)))
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "death" => death(c),
        "move" => moves(c),
        "bounce" => bounce(c),
        "batch" => batch(c),
        "extra" => extra(c),
        _ => unreachable!(),
    }
}
