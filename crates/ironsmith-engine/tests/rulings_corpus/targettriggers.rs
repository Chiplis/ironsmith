//! Compare the cast event with an object becoming targeted. Test actual
//! resolution above the originating stack entry before resolving that entry.
use super::myriad::fund;
use super::*;
use Target::Object as O;
use ironsmith::{
    AbilityKind, ChooseSpec, DecisionMaker, Effect, ManaCost, ObjectKind, ResolutionProgram,
    StackEntry, StaticAbility, Subtype, Target, TriggerEvent, TriggerQueue,
    decision::{
        SelectFirstDecisionMaker as First,
        calculate_effective_mana_cost_with_chosen_targets as quote,
    },
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    events::{BecomesTargetedEvent, SpellCastEvent},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    object::AttachmentTarget,
};
const BF: Zone = Zone::Battlefield;
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ','\''],"-"),"faces":[n]}))
        .remove(0)
}
fn body(g: &mut GameState, p: PlayerId, shroud: bool) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Test creature")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 8))
        .subtypes(vec![Subtype::Golem])
        .flying();
    g.create_object_from_definition(&if shroud { d.shroud() } else { d }.build(), p, BF)
}
#[derive(Default)]
struct Pick {
    ids: Vec<ObjectId>,
    reject: Option<ObjectId>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|x| x.legal)
            .take(c.min.max(1))
            .map(|x| x.index)
            .collect()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        if self.ids.iter().any(|i| v.contains(i)) {
            v.retain(|i| self.ids.contains(i));
            v.truncate(c.max.unwrap_or(v.len()));
        } else {
            v.truncate(c.min.max(1));
        }
        v
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(x) = self.reject {
            assert!(
                c.requirements
                    .iter()
                    .all(|r| !r.legal_targets.contains(&O(x)))
            );
        }
        if !self.ids.is_empty() {
            let ts: Vec<_> = self.ids.iter().copied().map(O).collect();
            for t in &ts {
                assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
            }
            ts
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn resolve(g: &mut GameState, ids: Vec<ObjectId>) {
    resolve_stack_entry_with(g, &mut Pick { ids, reject: None })
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn done(g: &mut GameState) {
    resolve(g, vec![])
}
fn push(g: &mut GameState, mut e: StackEntry, p: &ResolutionProgram, targets: Vec<Target>) {
    let r = reqs(
        g,
        p,
        e.controller,
        Some(e.object_id),
        e.chosen_modes.as_deref(),
    );
    e.target_assignments =
        build_target_assignments(&r, &targets, 0).expect("initial legal targets");
    e.targets = targets;
    g.push_to_stack(e);
}
fn spell(g: &mut GameState, p: PlayerId, name: &str, t: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(&real(name), p, Zone::Stack);
    if name == "Rancor" {
        g.object_mut(id).unwrap().ensure_aura_cast_spell_effect();
    }
    let pr = g.object(id).unwrap().spell_effect_owned().unwrap();
    push(g, StackEntry::new(id, p), &pr, t);
    id
}
fn observed(g: &mut GameState, src: ObjectId, target: Option<ObjectId>, count: usize) {
    let e = g.stack.last().unwrap();
    let ev = if let Some(x) = target {
        TriggerEvent::new_with_provenance(
            BecomesTargetedEvent::from_stack_entry(O(x), e),
            Default::default(),
        )
    } else {
        TriggerEvent::new_with_provenance(
            SpellCastEvent::from_completed_cast(e.object_id, e.controller, Zone::Hand, g),
            Default::default(),
        )
    };
    let mut q = TriggerQueue::new();
    q.entries.extend(
        ironsmith::check_triggers(g, &ev)
            .into_iter()
            .filter(|a| a.source == src),
    );
    assert_eq!(q.entries.len(), count, "matching triggers");
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn counter_under(g: &mut GameState) {
    let top = g.pop_from_stack().unwrap();
    let old = g.pop_from_stack().unwrap();
    g.move_object_by_effect(old.object_id, Zone::Graveyard)
        .unwrap();
    g.push_to_stack(top);
}
fn check_copies(g: &GameState, who: PlayerId, expected: &[ObjectId], width: usize, skip: usize) {
    let mut remaining = expected.to_vec();
    assert_eq!(g.stack.len(), skip + remaining.len(), "copy count");
    for e in g.stack.iter().skip(skip) {
        assert_eq!(e.controller, who);
        assert_eq!(e.targets.len(), width);
        let O(x) = e.targets[0] else { unreachable!() };
        assert!(e.targets.iter().all(|t| *t == O(x)));
        remaining.remove(
            remaining
                .iter()
                .position(|&i| i == x)
                .expect("one copy per legal recipient"),
        );
    }
}
fn kos(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let a = body(&mut g, A, false);
    let b = body(&mut g, A, false);
    body(&mut g, A, true);
    body(&mut g, B, false);
    let src = g.create_object_from_definition(&real("Kessig Wolf Run"), B, BF);
    // Mixed- and repeated-target fixtures put the Seeds program on an
    // activated ability, with the modal program taken from Boros Charm.
    let p = match c.id {
        1206 => real("Seeds of Strength").spell_effect.unwrap(),
        1208 => real("Boros Charm").spell_effect.unwrap(),
        _ => g
            .current_abilities(src)
            .unwrap()
            .into_iter()
            .filter_map(|a| match a.kind {
                AbilityKind::Activated(a) => Some(a.effects),
                _ => None,
            })
            .last()
            .unwrap(),
    };
    let mut e = StackEntry::ability(src, B, p.clone());
    if c.id == 1208 {
        e = e.with_chosen_modes(Some(vec![2]));
    } else if c.id != 1206 {
        e = e.with_x(3);
    }
    let width = if c.id == 1206 { 3 } else { 1 };
    if c.id == 1206 {
        let mut h = g.clone();
        push(&mut h, e.clone(), &p, vec![O(s), O(a), O(s)]);
        observed(&mut h, s, Some(s), 0);
    }
    push(&mut g, e, &p, vec![O(s); width]);
    observed(&mut g, s, Some(s), 1);
    let mut unpaid = g.clone();
    done(&mut unpaid);
    assert_eq!(unpaid.stack.len(), 1);
    fund(&mut g, "1r");
    done(&mut g);
    check_copies(&g, A, &[a, b], width, 1);
    assert_eq!(g.stack[0].controller, B);
    assert_eq!(g.stack[0].targets, vec![O(s); width]);
    for e in &g.stack[1..] {
        assert!(e.is_ability);
        assert_eq!(e.x_value, g.stack[0].x_value);
        assert_eq!(e.chosen_modes, g.stack[0].chosen_modes);
    }
    done(&mut g);
    done(&mut g);
    for x in [a, b] {
        if c.id == 1208 {
            assert!(g.object_has_ability(x, &StaticAbility::double_strike()));
        } else {
            assert_eq!(g.current_power(x), Some(5));
        }
    }
    done(&mut g);
}
fn spread(c: &Case) {
    let mag = matches!(c.id, 22178..=22184);
    let front = matches!(c.id, 25264..=25269);
    let precursor = matches!(c.id, 49885..=49892);
    let bill = matches!(c.id, 6333 | 6335);
    let mut g = if mag {
        GameState::new(vec!["A".into(), "B".into(), "C".into()], 20)
    } else {
        game()
    };
    let s = g.create_object_from_definition(&c.def, A, BF);
    let who = if precursor || c.id == 42715 { B } else { A };
    let original = if front {
        body(&mut g, A, false)
    } else if mag {
        body(&mut g, B, false)
    } else {
        s
    };
    let a = body(&mut g, if mag { PlayerId(2) } else { who }, false);
    let b = body(&mut g, if precursor { A } else { who }, false);
    body(&mut g, who, true);
    let aura = matches!(c.id, 23153 | 23158 | 25264 | 25269);
    let triple = matches!(c.id, 23156 | 25267 | 22179 | 49886);
    if matches!(c.id, 23158 | 25269) {
        g.create_object_from_definition(&real("Parallel Lives"), A, BF);
    }
    let name = if aura {
        "Rancor"
    } else if triple {
        "Seeds of Strength"
    } else if bill {
        "Repel the Darkness"
    } else {
        "Giant Growth"
    };
    if !aura {
        let mut h = g.clone();
        spell(
            &mut h,
            who,
            "Seeds of Strength",
            vec![O(original), O(original), O(b)],
        );
        observed(&mut h, s, None, 0);
    }
    if c.id == 22178 {
        let mut h = g.clone();
        h.move_object_by_effect(a, Zone::Exile).unwrap();
        spell(&mut h, A, name, vec![O(original)]);
        observed(&mut h, s, None, 0);
    }
    let width = if triple { 3 } else { 1 };
    let spell_id = if c.id == 22183 {
        // The cast owner records the copyable stack entry before the
        // original spell is countered. A synthetic event omits this.
        g.turn.active_player = who;
        g.turn.priority_player = Some(who);
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        let id = g.create_object_from_definition(&real(name), who, Zone::Hand);
        fund(&mut g, "g");
        let action = ironsmith::compute_legal_actions(&g, who).unwrap().into_iter()
            .find(|action| matches!(action, ironsmith::LegalAction::CastSpell { spell_id, .. } if *spell_id == id))
            .expect("Giant Growth is payable");
        super::myriad::act(&mut g, who, action, &mut Pick { ids: vec![original], reject: None }).unwrap();
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[0].targets, vec![O(original)]);
        g.stack[0].object_id
    } else {
        let id = spell(&mut g, who, name, vec![O(original); width]);
        observed(&mut g, s, None, 1);
        id
    };
    if c.id == 22178 {
        let mut h = g.clone();
        h.move_object_by_effect(a, Zone::Exile).unwrap();
        done(&mut h);
        assert_eq!(h.stack.len(), 1);
    }
    if c.id == 22183 {
        // Let the counter instruction retain the spell's last known
        // stack characteristics, including its targets.
        let source = g.new_object_id();
        g.push_to_stack(StackEntry::ability(
            source,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(spell_id))],
        ));
        done(&mut g);
        assert_eq!(g.stack.len(), 1, "only copy trigger remains");
        assert!(g.object(spell_id).is_none());
    }
    if c.scenario == "feather" {
        fund(&mut g, "4");
    }
    let count = g.turn_store.turn_history.total_spells_cast_this_turn();
    resolve(
        &mut g,
        if c.scenario == "feather" {
            vec![a, b]
        } else if mag || bill {
            vec![a]
        } else {
            vec![]
        },
    );
    assert_eq!(
        g.turn_store.turn_history.total_spells_cast_this_turn(),
        count
    );
    let expected = if mag || bill {
        vec![a]
    } else if front {
        let tokens: Vec<_> = g
            .battlefield
            .iter()
            .copied()
            .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
            .collect();
        assert_eq!(tokens.len(), if c.id == 25269 { 2 } else { 1 });
        let O(x) = g.stack.last().unwrap().targets[0] else {
            unreachable!()
        };
        assert!(tokens.contains(&x));
        vec![x]
    } else {
        vec![a, b]
    };
    let skip = usize::from(c.id != 22183);
    check_copies(&g, who, &expected, width, skip);
    for e in g.stack.iter().skip(skip) {
        assert_eq!(g.object(e.object_id).unwrap().kind, ObjectKind::SpellCopy);
    }
    while g.stack.len() > skip {
        done(&mut g);
    }
    if skip == 1 {
        assert_eq!(g.stack[0].object_id, spell_id);
        assert_eq!(g.stack[0].targets, vec![O(original); width]);
    }
    if aura {
        let copies: Vec<_> = g
            .battlefield
            .iter()
            .filter_map(|&i| {
                let o = g.object(i).unwrap();
                (o.kind == ObjectKind::Token && o.name == "Rancor").then_some(o.attached_to)
            })
            .collect();
        assert_eq!(copies.len(), expected.len());
        for &i in &expected {
            assert!(copies.contains(&Some(AttachmentTarget::Object(i))));
        }
    } else if bill {
        assert!(g.is_tapped(a));
    } else {
        for &x in &expected {
            assert_eq!(g.current_power(x), Some(if front { 4 } else { 5 }));
        }
    }
    if skip == 1 {
        done(&mut g);
    }
}
fn target_event(c: &Case) {
    let mut g = game();
    let d = if c.id == 52910 { &c.faces[1] } else { &c.def };
    let s = g.create_object_from_definition(d, A, BF);
    let x = if matches!(c.id, 31536 | 52910 | 64528) {
        body(&mut g, A, false)
    } else {
        s
    };
    if c.id == 64528 {
        g.add_counters(x, CounterType::PlusOnePlusOne, 4);
    }
    let sid = g.object(x).unwrap().stable_id;
    if matches!(c.id, 21505 | 24882) {
        let mut h = game();
        let on_stack = h.create_object_from_definition(d, A, Zone::Stack);
        h.push_to_stack(StackEntry::new(on_stack, A));
        spell(&mut h, B, "Counterspell", vec![O(on_stack)]);
        observed(&mut h, on_stack, Some(on_stack), 0);
    }
    if matches!(c.id, 17002 | 25294 | 52910 | 52412) {
        for k in 0..if c.id == 52412 { 2 } else { 4 } {
            for p in [A, B] {
                let mut h = g.clone();
                match k {
                    0 | 1 => {
                        spell(
                            &mut h,
                            p,
                            if k == 0 { "Rancor" } else { "Giant Growth" },
                            vec![O(x)],
                        );
                    }
                    _ => {
                        let a = body(&mut h, p, false);
                        let effects = real("Giant Growth").spell_effect.unwrap();
                        let mut e = StackEntry::ability(a, p, effects.clone());
                        if k == 3 {
                            e = e.with_triggering_event(TriggerEvent::new_with_provenance(
                                ironsmith::events::TapEvent::new(a),
                                Default::default(),
                            ));
                        }
                        push(&mut h, e, &effects, vec![O(x)]);
                    }
                }
                observed(&mut h, s, Some(x), usize::from(p == B));
                if p == B {
                    done(&mut h);
                    assert!(h.stack.is_empty(), "counter unpaid spell or ability");
                }
            }
        }
        return;
    }
    let before = g.current_toughness(x);
    let name = match c.id {
        37820 => "Rancor",
        24882 => "Disenchant",
        2406 | 65417 | 64528 => "Giant Growth",
        _ => "Repulse",
    };
    let p = if c.id == 37820 { A } else { B };
    g.create_object_from_definition(&real("Forest"), p, Zone::Library);
    spell(&mut g, p, name, vec![O(x)]);
    observed(&mut g, s, Some(x), 1);
    assert_eq!(g.stack.len(), 2);
    if c.id == 16570 {
        counter_under(&mut g);
    }
    done(&mut g);
    match c.id {
        2406 | 65417 => {
            assert_eq!(g.current_toughness(x), before.map(|t| t + 3));
            done(&mut g);
            assert_eq!(g.current_toughness(x), before.map(|t| t + 6));
        }
        24882 => assert_eq!(g.player(B).unwrap().life, 15),
        64528 => assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&i| g.current_has_subtype(i, Subtype::Insect)
                    && g.object(i).unwrap().kind == ObjectKind::Token)
                .count(),
            1
        ),
        _ => {
            let zone = match c.id {
                23043 => Zone::Library,
                48619 => Zone::Hand,
                21505 => Zone::Exile,
                _ => Zone::Graveyard,
            };
            assert_eq!(
                g.object(g.find_object_by_stable_id(sid).unwrap())
                    .unwrap()
                    .zone,
                zone
            );
            if c.id != 16570 {
                assert!(
                    validate_stack_entry_targets(&g, g.stack.last().unwrap())
                        .unwrap()
                        .2
                );
                done(&mut g);
                assert!(g.player(p).unwrap().hand.is_empty());
            }
        }
    }
}
fn retarget(c: &Case) {
    let mut g = game();
    let s = if c.id == 41458 {
        g.create_object_from_definition(&c.def, A, Zone::Stack)
    } else {
        g.create_object_from_definition(&c.def, A, BF)
    };
    let a = body(&mut g, B, false);
    let b = body(&mut g, A, false);
    let bad = body(&mut g, A, true);
    let old = if c.id == 59232 { s } else { a };
    let (name, ts) = match c.id {
        43823 => ("Seeds of Strength", vec![O(a); 3]),
        43825 => ("Blossoming Defense", vec![O(a)]),
        _ => ("Giant Growth", vec![O(old)]),
    };
    let x = spell(&mut g, B, name, ts.clone());
    if c.id == 42505 {
        let id = g.create_object_from_definition(&real("Redirect"), A, Zone::Stack);
        let p = g.object(id).unwrap().spell_effect_owned().unwrap();
        push(&mut g, StackEntry::new(id, A), &p, vec![O(x)]);
        resolve(&mut g, vec![s]);
        assert_eq!(g.stack[0].targets, vec![O(s)]);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        q.entries.retain(|e| e.source == s);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        done(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        return;
    }
    let (e, p) = if c.id == 41458 {
        (StackEntry::new(s, A), c.def.spell_effect.clone().unwrap())
    } else {
        let p = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(a) => Some(a.effects.clone()),
                AbilityKind::Triggered(a) => Some(a.effects.clone()),
                _ => None,
            })
            .unwrap();
        (StackEntry::ability(s, A, p.clone()), p)
    };
    if matches!(c.id, 41458 | 43824) {
        let mut h = g.clone();
        let mixed = spell(&mut h, B, "Gravitic Punch", vec![O(a), Target::Player(A)]);
        if c.id == 43824 {
            h.move_object_by_effect(a, Zone::Exile).unwrap();
        }
        let r = reqs(&h, &p, A, Some(s), None);
        if c.id == 43824 {
            assert!(!r[0].legal_targets.contains(&O(mixed)));
        } else if r[0].legal_targets.contains(&O(mixed)) {
            push(&mut h, e.clone(), &p, vec![O(mixed)]);
            done(&mut h);
            assert_eq!(h.stack[1].targets, vec![O(a), Target::Player(A)]);
        }
    }
    if c.id == 43823 {
        assert_eq!(g.stack.last().unwrap().targets, vec![O(a); 3]);
        let r = reqs(&g, &p, A, Some(s), None);
        assert!(
            r.iter().any(|t| t.legal_targets.contains(&O(x))),
            "Muck Drubb must be allowed to target Seeds of Strength with all three targets on one creature"
        );
    }
    push(&mut g, e, &p, vec![O(x)]);
    if matches!(c.id, 41458 | 59232) {
        resolve_stack_entry_with(
            &mut g,
            &mut Pick {
                ids: vec![b],
                reject: Some(bad),
            },
        )
        .unwrap()
        .expect_complete();
        assert_eq!(g.stack[0].targets, vec![O(b)]);
    } else {
        done(&mut g);
        if c.id == 43823 {
            // Current Oracle says "change a target". Seeds still qualifies
            // because all three slots originally named the same creature.
            assert_eq!(g.stack[0].targets.len(), 3);
            assert_eq!(g.stack[0].targets.iter().filter(|&&t| t == O(s)).count(), 1);
            assert_eq!(g.stack[0].targets.iter().filter(|&&t| t == O(a)).count(), 2);
            return;
        }
        assert_eq!(
            g.stack[0].targets,
            if c.id == 43825 {
                ts
            } else {
                vec![O(s); ts.len()]
            }
        );
    }
}
fn hero(c: &Case) {
    let mut g = game();
    let named = matches!(c.id, 12374 | 12375);
    let s = g.create_object_from_definition(
        &if named {
            real("Favored Hoplite")
        } else {
            c.def.clone()
        },
        A,
        BF,
    );
    let other = body(&mut g, A, false);
    let name = if named {
        "Colossal Heroics"
    } else {
        "Giant Growth"
    };
    if c.id == 12374 {
        let mut h = g.clone();
        spell(&mut h, A, "Seeds of Strength", vec![O(s); 3]);
        observed(&mut h, s, None, 1);
        done(&mut h);
        assert_eq!(h.counter_count(s, CounterType::PlusOnePlusOne), 1);
    }
    let mut h = g.clone();
    spell(&mut h, A, name, vec![O(s)]);
    observed(&mut h, s, None, 1);
    done(&mut h);
    let spellid = spell(&mut g, A, name, vec![O(other)]);
    observed(&mut g, s, None, 0);
    let response = spell(&mut g, A, "Redirect", vec![O(spellid)]);
    assert_ne!(response, spellid);
    resolve(&mut g, vec![s]);
    assert_eq!(g.stack[0].targets, vec![O(s)]);
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert!(!q.entries.iter().any(|e| e.source == s));
    g.push_to_stack(StackEntry::ability(
        other,
        A,
        vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(spellid), 1)],
    ));
    done(&mut g);
    assert_eq!(g.stack[1].targets, vec![O(s)]);
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert!(!q.entries.iter().any(|e| e.source == s));
}
fn tax(c: &Case) {
    for who in [A, B] {
        let mut g = game();
        let d = if c.id == 367 { &c.faces[1] } else { &c.def };
        let s = g.create_object_from_definition(d, A, BF);
        if c.id == 367 {
            assert!(g.attach_object_to_target(s, AttachmentTarget::Player(B)));
        }
        let x = if matches!(c.id, 36122 | 21334) {
            body(&mut g, A, false)
        } else {
            s
        };
        let y = if c.id == 61463 {
            g.create_object_from_definition(d, A, BF)
        } else {
            body(&mut g, A, false)
        };
        let unrelated = body(&mut g, B, false);
        if c.id == 21334 {
            g.set_as_commander(x, A);
            g.set_as_commander(y, A);
        }
        let first = if c.id == 367 { Target::Player(B) } else { O(x) };
        // The cost calculator consumes the locked target list. Supply enough
        // generic mana to distinguish full reductions from a floor at zero.
        let mut spell = real("Seeds of Strength");
        spell.card.mana_cost = Some(ManaCost::from_generic(6));
        let id = g.create_object_from_definition(&spell, who, Zone::Stack);
        g.refresh_continuous_state().unwrap();
        for (targets, distinct) in [
            (vec![first, first, first], 1),
            (vec![first, O(y), first], 2),
            (vec![O(unrelated); 3], 0),
        ] {
            let delta: i32 = match c.id {
                31123 => {
                    let n = distinct.max(1);
                    if who == A { -n } else { n }
                }
                _ if distinct == 0 => 0,
                61461..=61463 => {
                    if c.id == 61463 {
                        -2 * distinct
                    } else {
                        -2
                    }
                }
                19699 | 19703 => {
                    if who == A {
                        -2
                    } else {
                        2
                    }
                }
                367 => {
                    if who == A {
                        -1
                    } else {
                        0
                    }
                }
                _ if who == A => 0,
                365 => -1,
                9461 => distinct,
                35523 => 2 * distinct,
                21334 => 3,
                _ => 2,
            };
            let o = g.object(id).unwrap();
            let base = o.mana_cost_owned().unwrap();
            let cost = quote(&g, who, o, &base, &targets);
            assert_eq!(
                cost.generic_mana_total() as i32,
                6 + delta,
                "{targets:?}, caster {who:?}"
            );
        }
        if matches!(c.id, 365 | 19699 | 32117) {
            let aura = g.create_object_from_definition(&real("Arrest"), who, Zone::Stack);
            g.object_mut(aura).unwrap().ensure_aura_cast_spell_effect();
            let obj = g.object(aura).unwrap();
            let base = obj.mana_cost_owned().unwrap();
            let cost = quote(&g, who, obj, &base, &[first]);
            let expected = match (c.id, who) {
                (19699, A) => 0,
                (365, B) => 1,
                (_, B) => 4,
                _ => 2,
            };
            assert_eq!(cost.generic_mana_total(), expected);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "kos" => kos(c),
        "spread" | "feather" => spread(c),
        "event" => target_event(c),
        "retarget" => retarget(c),
        "hero" => hero(c),
        "tax" => tax(c),
        "performer" | "defiance" => announce(c),
        _ => unreachable!(),
    }
}
fn announce(c: &Case) {
    let mut g = game();
    let x = body(&mut g, A, false);
    let wild = c.id == 75124;
    let (d, cost, targets) = if wild {
        g.create_object_from_definition(&c.def, A, BF);
        (real("Seeds of Strength"), "gw", vec![x; 3])
    } else {
        body(&mut g, B, false);
        body(&mut g, B, true);
        if c.id == 51448 {
            g.create_object_from_definition(&real("Clever Lumimancer"), A, BF);
        }
        let (name, width) = match c.id {
            51449 => ("Seeds of Strength", 3),
            51451 => ("Shock", 1),
            _ => ("Giant Growth", 1),
        };
        spell(&mut g, B, name, vec![O(x); width]);
        (c.def.clone(), "3rr", vec![])
    };
    let id = g.create_object_from_definition(&d, A, Zone::Hand);
    let sid = g.object(id).unwrap().stable_id;
    fund(&mut g, cost);
    let action = ironsmith::compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,ironsmith::LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .expect("cast from hand");
    super::myriad::act(
        &mut g,
        A,
        action,
        &mut Pick {
            ids: targets,
            reject: None,
        },
    )
    .unwrap();
    let mut q = TriggerQueue::new();
    if !wild {
        done(&mut g);
    }
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    let s = g.find_object_by_stable_id(sid).unwrap();
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 2);
    if wild {
        assert_eq!(g.stack[0].targets, vec![O(x); 3]);
        done(&mut g);
        assert_eq!(g.current_power(x), Some(5));
        done(&mut g);
        assert_eq!(g.current_power(x), Some(8));
        return;
    }
    assert_eq!(g.stack[1].object_id, s);
    let mut expected: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&i| i != x && !g.object_has_ability(i, &StaticAbility::shroud()))
        .map(O)
        .collect();
    if c.id == 51451 {
        expected.extend([Target::Player(A), Target::Player(B)]);
    }
    let n = expected.len();
    done(&mut g);
    assert_eq!(g.stack.len(), n + 1);
    assert_eq!(g.stack[0].controller, B);
    for e in &g.stack[1..] {
        assert_eq!(e.controller, A);
        assert_eq!(e.targets.len(), g.stack[0].targets.len());
        let t = e.targets[0];
        assert!(e.targets.iter().all(|&x| x == t));
        expected.remove(expected.iter().position(|&i| i == t).unwrap());
    }
    if c.id == 51448 {
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(q.entries.len(), n, "magecraft per copy");
    }
    while g.stack.len() > 1 {
        done(&mut g);
    }
    assert_eq!(g.current_power(x), Some(2));
    done(&mut g);
    if c.id == 51451 {
        assert_eq!(g.damage_on(x), 2);
    } else {
        assert_eq!(g.current_power(x), Some(5));
    }
}
