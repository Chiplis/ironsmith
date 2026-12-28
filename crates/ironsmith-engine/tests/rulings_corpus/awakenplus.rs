//! Check the printed awaken overlay and contrast a spell with a second target
//! against one whose only target is the land. The two generic Gatherer notes
//! occur on cards where the described target count is impossible.
use super::*;
use Target::{Object as O, Player as P};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ResolutionProgram, StackEntry,
    StaticAbility, Step, Subtype, Supertype, Target, TriggerEvent, TriggerQueue,
    apply_attacker_declarations,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::SelectObjectsContext,
    events::SpellCastEvent,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets as validate,
    },
    object::AttachmentTarget,
};
const BF: Zone = Zone::Battlefield;
fn real(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn bind(g: &mut GameState, mut e: StackEntry, p: &ResolutionProgram, t: Vec<Target>) {
    let r = requirements(g, p, A, Some(e.object_id), e.chosen_modes.as_deref());
    e.target_assignments = build_target_assignments(&r, &t, 0).unwrap();
    e.targets = t;
    g.push_to_stack(e);
}
fn cast(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>, mode: Option<usize>) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    let mut e = StackEntry::new(id, A).with_chosen_modes(mode.map(|m| vec![m]));
    if d.card.name == "Dark Salvation" {
        g.object_mut(id).unwrap().x_value = Some(2);
        e = e.with_x(2);
    }
    bind(g, e, d.spell_effect.as_ref().unwrap(), ts);
    id
}
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn put(g: &mut GameState, src: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let ab = &g.object(src).unwrap().abilities;
    let (i, program) = ab
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("animation program");
    let req = requirements(g, &program, A, Some(src), None);
    for (r, t) in req.iter().zip(&targets) {
        assert!(r.legal_targets.contains(t), "{t:?}");
    }
    let mut e = StackEntry::ability(src, A, program)
        .with_ability_index(i)
        .with_targets(targets)
        .with_x(3);
    e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    g.push_to_stack(e);
}
fn plot(ty: Subtype) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Unusual plot")
        .card_types(vec![Land, Artifact])
        .supertypes(vec![Supertype::Snow])
        .subtypes(vec![ty])
        .build()
}
fn land(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&plot(Subtype::Forest), p, Zone::Battlefield)
}
fn mana(g: &GameState, id: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==id))
}
fn sickness(g: &mut GameState, id: ObjectId, land: bool) {
    g.turn.priority_player = Some(A);
    g.untap(id);
    for ready in [false, true] {
        if ready {
            g.remove_summoning_sickness(id)
        } else {
            g.set_summoning_sick(id)
        }
        assert_eq!(ironsmith::can_attack(g.object(id).unwrap(), g), ready);
        if land {
            assert_eq!(mana(g, id), ready);
        }
    }
}
fn stats(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert!(g.current_is_creature(x));
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
}
fn declare(g: &mut GameState, x: ObjectId) -> (CombatState, TriggerQueue) {
    g.remove_summoning_sickness(x);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    (combat, q)
}
fn fire(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    while !g.stack.is_empty() {
        solve(g);
    }
}
fn awaken(d: &CardDefinition) {
    let mut g = game();
    let l = land(&mut g, A);
    let b = g.create_object_from_definition(&real("Grizzly Bears"), B, BF);
    let bs = g.object(b).unwrap().stable_id;
    if d.card.name == "Sheer Drop" {
        g.tap(b);
    }
    let mut ts = match d.card.name.as_str() {
        "Clutch of Currents" | "Roil Spout" | "Sheer Drop" | "Earthen Arms" | "Ruinous Path"
        | "Rush of Ice" => vec![O(b)],
        "Encircling Fissure" | "Mire's Malice" => vec![P(B)],
        "Scatter to the Winds" => {
            let x = g.create_object_from_definition(&real("Shock"), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, B).with_targets(vec![P(A)]));
            vec![O(x)]
        }
        _ => vec![],
    };
    let multiple = !ts.is_empty();
    ts.push(O(l));
    for _ in 0..3 {
        g.create_object_from_definition(&plot(Subtype::Swamp), A, Zone::Library);
        g.create_object_from_definition(&plot(Subtype::Swamp), B, Zone::Hand);
    }
    let spell = g.create_object_from_definition(d, A, Zone::Stack);
    let sid = g.object(spell).unwrap().stable_id;
    let p = ResolutionProgram::from_effects(
        d.alternative_casts
            .iter()
            .find_map(|m| m.awaken_effects())
            .unwrap()
            .to_vec(),
    );
    let o = g.object_mut(spell).unwrap();
    o.begin_stack_program_overlay();
    o.spell_effect = Some(p.clone().into());
    bind(&mut g, StackEntry::new(spell, A), &p, ts);
    for lost in [true, false] {
        let mut h = g.clone();
        if lost {
            h.move_object_by_effect(l, Zone::Exile).unwrap();
        }
        let fail = lost && !multiple;
        assert_eq!(validate(&h, h.stack.last().unwrap()).unwrap().2, fail);
        solve(&mut h);
        if lost {
            assert!(!h.battlefield.contains(&l));
        } else {
            assert!(h.current_is_creature(l) && h.counter_count(l, PLUS) > 0);
        }
        match d.card.name.as_str() {
            "Part the Waterveil" => {
                assert_eq!(
                    h.object(h.find_object_by_stable_id(sid).unwrap())
                        .unwrap()
                        .zone,
                    if fail { Zone::Graveyard } else { Zone::Exile }
                );
                h.next_turn();
                assert_eq!(h.turn.active_player, if fail { B } else { A });
            }
            "Coastal Discovery" => {
                assert_eq!(h.player(A).unwrap().hand.len(), if fail { 0 } else { 2 })
            }
            "Boiling Earth" => assert_eq!(h.damage_on(b), u32::from(!fail)),
            "Rising Miasma" => assert_eq!(h.current_power(b), Some(if fail { 2 } else { 0 })),
            "Planar Outburst" => assert_eq!(h.battlefield.contains(&b), fail),
            "Mire's Malice" => assert_eq!(h.player(B).unwrap().hand.len(), 1),
            "Encircling Fissure" => {
                assert!(!h.effect_store.prevention_effects.shields().is_empty())
            }
            "Scatter to the Winds" => assert!(h.stack.is_empty()),
            "Earthen Arms" => assert_eq!(h.counter_count(b, PLUS), 2),
            "Rush of Ice" => assert!(h.is_tapped(b)),
            "Ondu Rising" => {
                let later = creature(&mut h, "Later", 3, 4);
                for x in if lost { vec![later] } else { vec![l, later] } {
                    let mut j = h.clone();
                    let (combat, q) = declare(&mut j, x);
                    j.combat = Some(combat);
                    fire(&mut j, q);
                    assert_eq!(j.object_has_ability(x, &StaticAbility::lifelink()), !fail);
                }
            }
            n => assert_eq!(
                h.object(h.find_object_by_stable_id(bs).unwrap())
                    .unwrap()
                    .zone,
                match n {
                    "Clutch of Currents" => Zone::Hand,
                    "Roil Spout" => Zone::Library,
                    _ => Zone::Graveyard,
                }
            ),
        }
    }
}
fn token(g: &mut GameState, x: ObjectId) -> ObjectId {
    let old = g.battlefield.clone();
    g.push_to_stack(StackEntry::ability(
        x,
        A,
        vec![Effect::create_token_copy(ChooseSpec::SpecificObject(x))],
    ));
    solve(g);
    *g.battlefield.iter().find(|y| !old.contains(y)).unwrap()
}
fn lands(c: &Case) {
    let mut g = game();
    let ty = if c.id == 23331 {
        Subtype::Swamp
    } else {
        Subtype::Forest
    };
    let l = if matches!(c.id, 4622 | 32280) {
        g.create_object_from_definition(&real("Mountain"), A, BF)
    } else {
        g.create_object_from_definition(&plot(ty), A, BF)
    };
    match c.id {
        4622 | 32280 => {
            let s = g.create_object_from_definition(&c.def, A, BF);
            if c.id == 4622 {
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(l)));
                g.refresh_continuous_state().unwrap();
            } else {
                put(&mut g, s, false, 0, vec![O(l)]);
                solve(&mut g);
            }
            assert!(g.current_is_creature(l));
            let copy = token(&mut g, l);
            assert!(
                g.current_has_card_type(copy, Land)
                    && g.current_has_subtype(copy, Subtype::Mountain)
                    && !g.current_is_creature(copy)
            );
            assert!(!g.object_has_ability(copy, &StaticAbility::haste()));
        }
        13053 => {
            let other = land(&mut g, A);
            let a = creature(&mut g, "Ordinary", 2, 2);
            let d = CardDefinitionBuilder::new(CardId::new(), "Dryad")
                .card_types(vec![Land, Creature])
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            let both = g.create_object_from_definition(&d, A, BF);
            let spell = cast(&mut g, &c.def, vec![O(both)], Some(0));
            let r = requirements(
                &g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(spell),
                Some(&[0]),
            );
            for x in [l, other, a] {
                assert!(!r[0].legal_targets.contains(&O(x)));
            }
            solve(&mut g);
            assert!(!g.battlefield.contains(&both));
        }
        30355 => {
            let s = g.create_object_from_definition(&c.def, A, BF);
            g.tap(s);
            put(&mut g, s, false, 0, vec![O(l)]);
            let mut h = g.clone();
            h.move_object_by_effect(s, Zone::Exile).unwrap();
            solve(&mut h);
            assert!(!h.current_is_creature(l));
            solve(&mut g);
            stats(&g, l, 5, 5);
        }
        23331 | 35839 | 35850 => {
            if c.id == 35839 {
                cast(&mut g, &c.def, vec![O(l)], Some(0));
            } else {
                let s = g.create_object_from_definition(&c.def, A, BF);
                put(&mut g, s, false, 0, vec![O(l)]);
            }
            solve(&mut g);
            assert!(
                g.current_has_card_type(l, Land)
                    && g.current_has_card_type(l, Artifact)
                    && g.current_has_supertype(l, Supertype::Snow)
                    && g.current_has_subtype(l, ty)
                    && mana(&g, l)
            );
            if c.id == 23331 {
                stats(&g, l, 3, 5);
            } else {
                stats(&g, l, 1, 1);
            }
        }
        38713 | 45562 | 65497 => {
            match c.id {
                45562 => {
                    let s = g.create_object_from_definition(&c.faces[1], A, BF);
                    put(&mut g, s, false, 2, vec![O(l)]);
                }
                38713 => {
                    cast(&mut g, &c.faces[0], vec![], None);
                }
                _ => {
                    cast(&mut g, &c.def, vec![O(l)], None);
                }
            }
            solve(&mut g);
            assert!(g.current_is_creature(l));
            sickness(&mut g, l, true);
        }
        53031 => {
            let mut ids = vec![];
            for t in [Artifact, Land, Enchantment] {
                let d = CardDefinitionBuilder::new(CardId::new(), "Buried")
                    .card_types(vec![t, Creature])
                    .subtypes(vec![Subtype::Human])
                    .power_toughness(PowerToughness::fixed(1, 2))
                    .build();
                let x = g.create_object_from_definition(&d, A, Zone::Graveyard);
                ids.push(x);
            }
            let st: Vec<_> = ids
                .iter()
                .map(|&x| g.object(x).unwrap().stable_id)
                .collect();
            cast(&mut g, &c.def, ids.into_iter().map(O).collect(), None);
            solve(&mut g);
            for sid in st {
                let x = g.find_object_by_stable_id(sid).unwrap();
                assert!(
                    g.battlefield.contains(&x)
                        && g.current_has_subtype(x, Subtype::Human)
                        && g.current_has_subtype(x, Subtype::Elemental)
                );
                stats(&g, x, 5, 5);
            }
        }
        67745 => {
            let s = g.create_object_from_definition(&c.def, A, BF);
            g.tap(s);
            put(&mut g, s, false, 1, vec![O(l)]);
            solve(&mut g);
            assert!(g.is_tapped(s) && !g.is_tapped(l) && g.current_has_subtype(s, Subtype::Forest));
        }
        _ => unreachable!(),
    }
}
struct Pick(ObjectId);
impl DecisionMaker for Pick {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert!(c.candidates.iter().any(|x| x.legal && x.id == self.0));
        vec![self.0]
    }
}
fn morph(g: &mut GameState, d: &CardDefinition, targets: &[ObjectId], src: ObjectId) {
    cast(g, d, targets.iter().copied().map(O).collect(), None);
    resolve_stack_entry_with(g, &mut Pick(src))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn copy(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "Small", 1, 2);
    let y = creature(&mut g, "Other", 2, 3);
    let mut src = creature(&mut g, "Large", 5, 6);
    match c.id {
        49614 => {
            cast(&mut g, &real("Giant Growth"), vec![O(x)], None);
            solve(&mut g);
            stats(&g, x, 4, 5);
        }
        49618 => {
            morph(&mut g, &c.def, &[y], src);
            stats(&g, y, 5, 6);
            src = y;
        }
        49619 => {
            src = y;
        }
        49621 => {
            g.add_counters(src, PLUS, 2);
            cast(&mut g, &real("Giant Growth"), vec![O(src)], None);
            solve(&mut g);
            stats(&g, src, 10, 11);
        }
        49622 => {
            src = land(&mut g, A);
            cast(
                &mut g,
                &subject(&json!({"route":"life-death","faces":["Life","Death"]}))[0],
                vec![],
                None,
            );
            solve(&mut g);
            assert!(g.current_is_creature(src));
        }
        _ => unreachable!(),
    }
    let ts = if c.id == 49618 { vec![x] } else { vec![x, y] };
    morph(&mut g, &c.def, &ts, src);
    match c.id {
        49614 => {
            stats(&g, x, 8, 9);
            stats(&g, y, 5, 6);
        }
        49619 => {
            stats(&g, x, 2, 3);
            stats(&g, y, 2, 3);
        }
        49622 => {
            for id in ts {
                assert!(g.current_has_card_type(id, Land) && !g.current_is_creature(id));
            }
        }
        _ => stats(&g, x, 5, 6),
    }
}
fn support(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "One", 2, 3);
    let y = creature(&mut g, "Two", 3, 4);
    if c.id == 70313 {
        let [a, b] = [0, 1].map(|_| g.create_object_from_definition(&real("Soul Warden"), A, BF));
        cast(&mut g, &c.def, vec![O(a), O(b)], None);
        solve(&mut g);
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        q.entries.retain(|e| e.source != a && e.source != b);
        assert_eq!(q.entries.len(), 2);
        fire(&mut g, q);
        assert_eq!(g.player(A).unwrap().life, 22);
        return;
    }
    let s = g.create_object_from_definition(&c.def, A, BF);
    match c.id {
        27038 | 27042 => {
            let victim = if c.id == 27038 { s } else { x };
            g.add_counters(victim, PLUS, 3);
            g.mark_damage(victim, 20);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
            assert!(!g.battlefield.contains(&victim));
            fire(&mut g, q);
            assert_eq!(g.player(A).unwrap().life, 22);
        }
        61028 => {
            put(&mut g, s, true, 1, vec![O(x), O(y)]);
            for n in 0..3 {
                let mut h = g.clone();
                for id in [x, y].into_iter().take(n) {
                    h.move_object_by_effect(id, Zone::Exile).unwrap();
                }
                assert_eq!(validate(&h, h.stack.last().unwrap()).unwrap().2, n == 2);
                solve(&mut h);
                if n < 2 {
                    assert_eq!(h.counter_count(y, PLUS), 1);
                }
            }
        }
        68882 => {
            g.add_counters(x, PLUS, 1);
            let sid = g.object(x).unwrap().stable_id;
            put(&mut g, s, false, 0, vec![O(x)]);
            for early in [false, true] {
                let mut h = g.clone();
                if !early {
                    solve(&mut h);
                }
                h.remove_counters(x, PLUS, 1, None, None).unwrap();
                if early {
                    assert!(validate(&h, h.stack.last().unwrap()).unwrap().2);
                    solve(&mut h);
                }
                h.mark_damage(x, 8);
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::check_and_apply_sbas(&mut h, &mut q).unwrap();
                fire(&mut h, q);
                assert_eq!(
                    h.object(h.find_object_by_stable_id(sid).unwrap())
                        .unwrap()
                        .zone,
                    if early { Zone::Graveyard } else { Zone::Hand }
                );
            }
        }
        _ => unreachable!(),
    }
}
fn strive(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "Other", 2, 5);
    match c.id {
        9411 => {
            let third = PlayerId(2);
            g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
            for p in [B, B, third] {
                g.create_object_from_definition(&real("Grizzly Bears"), p, BF);
            }
            cast(&mut g, &c.def, vec![P(B), P(third)], None);
            for lose in [false, true] {
                let mut h = g.clone();
                if lose {
                    h.create_object_from_definition(&real("Leyline of Sanctity"), B, BF);
                }
                solve(&mut h);
                assert_eq!(
                    h.battlefield
                        .iter()
                        .filter(|&&id| h.current_controller(id) == Some(A))
                        .count(),
                    if lose { 1 } else { 3 }
                );
            }
        }
        7979 => {
            let s = g.create_object_from_definition(&c.def, A, BF);
            let p = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Triggered(t) => Some(t.effects.clone()),
                    _ => None,
                })
                .unwrap();
            let r = requirements(&g, &p, A, Some(s), None);
            assert_eq!(r.len(), 2);
            assert!(
                r.iter()
                    .all(|a| a.min_targets == 0 && a.legal_targets.contains(&O(x)))
            );
            put(&mut g, s, true, 0, vec![]);
            solve(&mut g);
        }
        15378 => {
            let y = creature(&mut g, "Second", 1, 2);
            let spell = cast(&mut g, &c.def, vec![P(A), O(x)], None);
            let r = requirements(
                &g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(spell),
                None,
            );
            assert!(build_target_assignments(&r, &[P(A), O(x), O(y)], 0).is_err());
            solve(&mut g);
            stats(&g, x, 0, 3);
            stats(&g, y, 1, 2);
        }
        _ => {
            let rhino = c.id == 27496;
            let d = if rhino {
                c.def.clone()
            } else {
                real("Favored Hoplite")
            };
            let a = g.create_object_from_definition(&d, A, BF);
            if rhino {
                g.create_object_from_definition(&plot(Subtype::Forest), A, Zone::Library);
            }
            if c.id == 12372 {
                g.tap(x);
            }
            let spell = if rhino {
                cast(
                    &mut g,
                    &real("Seeds of Strength"),
                    vec![O(a), O(a), O(x)],
                    None,
                )
            } else {
                cast(&mut g, &c.def, vec![O(a), O(x)], None)
            };
            let ev = TriggerEvent::new_with_provenance(
                SpellCastEvent::from_completed_cast(spell, A, Zone::Hand, &g),
                Default::default(),
            );
            let mut q = TriggerQueue::new();
            q.entries.extend(ironsmith::check_triggers(&g, &ev));
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            solve(&mut g);
            assert_eq!(g.stack.last().unwrap().object_id, spell);
            if rhino {
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            } else {
                assert_eq!(g.counter_count(a, PLUS), 1);
            }
            solve(&mut g);
            if c.id == 60625 {
                assert_eq!(g.counter_count(a, PLUS), 2);
                assert_eq!(g.counter_count(x, PLUS), 0);
            }
            if matches!(c.id, 12372 | 12373) {
                stats(&g, x, 4, 7);
                stats(&g, a, 4, 5);
                assert!(!g.is_tapped(x));
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "shared:sole" => {
            awaken(&c.def);
            awaken(&real("Coastal Discovery"));
        }
        "shared:partial" => {
            awaken(&c.def);
            awaken(&real("Clutch of Currents"));
        }
        "waterveil" | "ondu" => awaken(&c.def),
        "lands" => lands(c),
        "support" => support(c),
        "copy" => copy(c),
        "strive" => strive(c),
        _ => unreachable!(),
    }
}
