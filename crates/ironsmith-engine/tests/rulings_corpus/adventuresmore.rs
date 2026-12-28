//! Track one physical card across its face change, its cast trigger and
//! resolution. Use the printed linked definitions for all multiform donors.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    CastingMethod, ChooseSpec, CombatState, DecisionMaker, Effect, EffectContext, LegalAction,
    ManaCost, ManaSymbol, ObjectFilter, ObjectKind, PlayerFilter, StackEntry, Step, Subtype,
    Target, TriggerQueue, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        build_target_assignments, check_and_apply_sbas,
        extract_target_requirements_from_program_with_modes as reqs, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    static_abilities::StaticAbilityId as Kw,
};
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const H: Zone = Zone::Hand;
const L: Zone = Zone::Library;
const EX: Zone = Zone::Exile;
const S: Zone = Zone::Stack;
#[derive(Default)]
struct Pick {
    want: &'static str,
    no: bool,
    targets: Vec<Target>,
    object: Option<ObjectId>,
    x: u32,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.max(c.min).min(c.max)
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|t| t.legal)
            .map(|t| t.id)
            .collect();
        if let Some(x) = self.object {
            v.sort_by_key(|&id| id != x);
        }
        v.truncate(if self.no { c.min } else { c.min.max(1) });
        v
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.no && !self.want.is_empty() {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.contains(self.want))
            {
                return vec![o.index];
            }
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(if self.no { c.min } else { c.min.max(1) })
            .map(|o| o.index)
            .collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.targets.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.targets.clone()
        }
    }
}
fn real(r: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn register(g: &mut GameState, d: &[CardDefinition]) {
    for f in d {
        g.register_linked_face_definition(f);
    }
}
fn pair(g: &mut GameState, k: usize) -> Vec<CardDefinition> {
    let (route, faces) = match k {
        0 => (
            "curious-pair-treats-to-share",
            ["Curious Pair", "Treats to Share"],
        ),
        1 => ("thrash-threat", ["Thrash", "Threat"]),
        2 => ("bonecrusher-giant-stomp", ["Bonecrusher Giant", "Stomp"]),
        3 => (
            "runescale-stormbrood-chilling-screech",
            ["Runescale Stormbrood", "Chilling Screech"],
        ),
        _ => ("fire-ice", ["Fire", "Ice"]),
    };
    let d = subject(&json!({"route":route,"faces":faces}));
    register(g, &d);
    d
}
fn body() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(1, 3))
}
fn enemy(g: &mut GameState) -> ObjectId {
    g.create_object_from_definition(&body().build(), B, BF)
}
fn budget(g: &mut GameState, d: &CardDefinition) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (m, n) = match pip[0] {
            ManaSymbol::X => continue,
            ManaSymbol::Generic(n) => (ManaSymbol::Colorless, n as u32),
            s => (s, 1),
        };
        g.player_mut(A).unwrap().mana_pool.add(m, n);
    }
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    resolve(g, &mut Pick::default())
}
fn queue(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick::default()).unwrap();
}
fn offer(g: &GameState, x: ObjectId, face: usize) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| match a {
            LegalAction::CastSpell {
                spell_id,
                casting_method,
                ..
            } if *spell_id == x => {
                face == match casting_method.origin_method() {
                    CastingMethod::SplitOtherHalf
                    | CastingMethod::SplitOtherHalfPlayFrom { .. } => 1,
                    CastingMethod::Fuse => 2,
                    _ => 0,
                }
            }
            _ => false,
        })
}
fn cast(g: &mut GameState, x: ObjectId, face: usize, dm: &mut Pick) -> ObjectId {
    let k = g.object(x).unwrap().stable_id;
    let a = offer(g, x, face).expect("expected this casting face");
    act(g, A, a, dm).unwrap();
    let spell = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(spell).unwrap().zone, S);
    spell
}
fn stage(g: &mut GameState, s: ObjectId, i: usize, targets: Vec<Target>) {
    let o = g.object(s).unwrap();
    let mut iter = o.abilities.iter().filter_map(|a| match &a.kind {
        AbilityKind::Triggered(t) => Some(t.effects.clone()),
        AbilityKind::Activated(t) => Some(t.effects.clone()),
        _ => None,
    });
    let p = if i == usize::MAX {
        iter.last()
    } else {
        iter.nth(i)
    }
    .unwrap();
    let e = StackEntry::ability(s, A, p)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(targets);
    g.push_to_stack(e);
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) -> ObjectId {
    let x = g.create_object_from_definition(d, A, S);
    g.push_to_stack(StackEntry::new(x, A).with_targets(ts));
    x
}
fn counter(g: &mut GameState, x: ObjectId) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(x))],
    ));
    pop(g)
}
fn watch(c: &Case) {
    let front = matches!(c.id, 19514 | 25896 | 36475 | 74146);
    let mut base = game();
    let d = if c.id == 36475 {
        c.faces.clone()
    } else {
        pair(&mut base, 0)
    };
    let watcher = if c.id == 36475 {
        real("edgewall-innkeeper", "Edgewall Innkeeper")
    } else {
        c.def.clone()
    };
    for face in if front { [0, 1] } else { [1, 0] } {
        let mut g = base.clone();
        register(&mut g, &d);
        let s = g.create_object_from_definition(&watcher, A, BF);
        g.create_object_from_definition(&body().build(), A, L);
        let x = g.create_object_from_definition(&d[0], A, H);
        budget(&mut g, &d[face]);
        let mut dm = Pick::default();
        if matches!(c.id, 39810 | 39811) {
            dm.targets = vec![Target::Player(B)];
        }
        let id = cast(&mut g, x, face, &mut dm);
        assert_eq!(g.current_name(id).unwrap(), d[face].card.name);
        let triggers = face == usize::from(!front);
        assert_eq!(
            g.stack.len(),
            1 + usize::from(triggers),
            "face {face}, watcher {s:?}, stack {:?}",
            g.stack.iter().map(|e| e.object_id).collect::<Vec<_>>()
        );
        if !triggers {
            continue;
        }
        assert_eq!(g.stack[1].object_id, s);
        assert_eq!(g.stack[0].object_id, id);
        let stop = matches!(c.id, 10730 | 39831);
        if stop {
            counter(&mut g, id);
            assert_eq!(g.stack.len(), 1);
        }
        let power = g.calculated_power(s);
        pop(&mut g);
        match c.id {
            19514 | 36475 | 63155 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
            25896 => assert_eq!(g.calculated_power(s), power.map(|v| v + 1)),
            74146 => assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), 1),
            39810 | 39811 => assert_eq!(g.player(B).unwrap().life, 19),
            _ => {
                assert_eq!(g.stack.len(), if stop { 1 } else { 2 });
                let copy = g.stack.last().unwrap().object_id;
                assert_ne!(copy, id);
                let key = g.object(copy).unwrap().stable_id;
                assert_eq!(g.current_name(copy).unwrap(), d[1].card.name);
                pop(&mut g);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&i| g.object(i).unwrap().kind == ObjectKind::Token)
                        .count(),
                    1
                );
                if matches!(c.id, 10731 | 39829) {
                    let ex = g.find_object_by_stable_id(key).unwrap();
                    assert!(g.exile.contains(&ex));
                    check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
                    assert!(g.find_object_by_stable_id(key).is_none());
                }
                if !stop {
                    assert_eq!(g.stack[0].object_id, id);
                    pop(&mut g);
                    assert_eq!(g.battlefield.len(), 3);
                }
            }
        }
    }
}
fn exiled(c: &Case) {
    let mut g = game();
    let d = pair(&mut g, 0);
    if matches!(c.id, 44174 | 44175) {
        g.create_object_from_definition(&c.def, A, BF);
        for def in [&body().build(), &d[0]] {
            let x = spell(&mut g, def, vec![]);
            let k = g.object(x).unwrap().stable_id;
            pop(&mut g);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(
                g.counter_count(y, CounterType::PlusOnePlusOne),
                u32::from(def.card.id == d[0].card.id)
            );
        }
        return;
    }
    let a = g.create_object_from_definition(&d[0], A, EX);
    let b = g.create_object_from_definition(&d[0], B, EX);
    let other = g.create_object_from_definition(&body().build(), B, EX);
    if c.id == 31673 {
        let s = g.create_object_from_definition(&c.def, A, BF);
        assert!(g.current_has_static_ability_id(s, Kw::Haste));
        g.move_object_by_effect(a, GY).unwrap();
        g.refresh_continuous_state().unwrap();
        assert!(!g.current_has_static_ability_id(s, Kw::Haste));
        return;
    }
    if c.id == 57637 {
        let s = g.create_object_from_definition(&c.def, A, BF);
        let p = c
            .def
            .abilities
            .iter()
            .find_map(|a| {
                if let AbilityKind::Triggered(t) = &a.kind {
                    Some(t.effects.clone())
                } else {
                    None
                }
            })
            .unwrap();
        let modes = vec![0, 1];
        let req = reqs(&g, &p, A, Some(s), Some(&modes));
        assert_eq!(req.len(), 2);
        for (i, id) in [a, b].into_iter().enumerate() {
            assert_eq!(req[i].legal_targets, vec![Target::Object(id)]);
        }
        let targets = vec![Target::Object(a), Target::Object(b)];
        let mut e = StackEntry::ability(s, A, p)
            .with_chosen_modes(Some(modes))
            .with_targets(targets.clone());
        e.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
        g.push_to_stack(e);
        pop(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        assert_eq!(g.player(B).unwrap().library.len(), 1);
        return;
    }
    for land in [false, true] {
        let mut h = g.clone();
        if land {
            h.create_object_from_definition(&real("forest", "Forest"), B, H);
        }
        spell(&mut h, &c.def, vec![Target::Player(B)]);
        resolve(
            &mut h,
            &mut Pick {
                object: Some(b),
                ..Default::default()
            },
        );
        assert!(!h.exile.contains(&b));
        assert!(h.exile.contains(&a) && h.exile.contains(&other));
        assert_eq!(h.player(B).unwrap().graveyard.len(), 1);
        assert_eq!(h.player(B).unwrap().hand.len(), usize::from(land));
    }
}
fn journey(c: &Case) {
    let mut g = game();
    register(&mut g, &c.faces);
    if c.id == 36473 {
        for n in [0, 1, 3] {
            let mut h = g.clone();
            for _ in 0..n {
                h.create_object_from_definition(
                    &CardDefinitionBuilder::new(CardId::new(), "Relic")
                        .card_types(vec![Artifact])
                        .build(),
                    B,
                    BF,
                );
            }
            let x = h.create_object_from_definition(&c.def, A, H);
            budget(&mut h, &c.faces[1]);
            cast(&mut h, x, 1, &mut Pick::default());
            pop(&mut h);
            assert_eq!(
                h.battlefield
                    .iter()
                    .filter(|&&i| h.object(i).unwrap().kind == ObjectKind::Token)
                    .count(),
                if n == 0 { 1 } else { 2 }
            );
        }
        return;
    }
    let doctor = body().subtypes(vec![Subtype::Doctor]).build();
    for _ in 0..2 {
        g.create_object_from_definition(&doctor, A, BF);
    }
    g.create_object_from_definition(&doctor, A, L);
    let x = g.create_object_from_definition(&c.def, A, H);
    let k = g.object(x).unwrap().stable_id;
    if c.id == 70237 {
        let source = g.new_object_id();
        let mut f = ObjectFilter::default()
            .in_zone(H)
            .with_subtype(Subtype::Adventure);
        f.specific = Some(x);
        g.push_to_stack(StackEntry::ability(
            source,
            A,
            vec![Effect::gain_life(ironsmith::Value::Count(f))],
        ));
        pop(&mut g);
        assert_eq!(g.player(A).unwrap().life, 21);
        return;
    }
    budget(&mut g, &c.faces[0]);
    budget(&mut g, &c.faces[1]);
    let mut other = g.clone();
    let ex = other.move_object_by_effect(x, EX).unwrap();
    assert!(offer(&other, ex, 0).is_none());
    let spell = cast(&mut g, x, 1, &mut Pick::default());
    let mut h = g.clone();
    counter(&mut h, spell);
    let dead = h.find_object_by_stable_id(k).unwrap();
    assert_eq!(h.object(dead).unwrap().zone, GY);
    assert!(offer(&h, dead, 0).is_none());
    pop(&mut g);
    let id = g.find_object_by_stable_id(k).unwrap();
    assert!(g.exile.contains(&id));
    assert!(g.is_adventure_exiled(id));
    assert!(offer(&g, id, 0).is_some());
    assert!(offer(&g, id, 1).is_none());
    let mut h = g.clone();
    h.turn.active_player = B;
    assert!(offer(&h, id, 0).is_none());
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, A, vec![Effect::gain_life(1)]));
    assert!(offer(&g, id, 0).is_none());
    pop(&mut g);
    cast(&mut g, id, 0, &mut Pick::default());
}
fn permission(c: &Case) {
    let mut g = game();
    register(&mut g, &c.faces);
    if matches!(c.id, 71267 | 74793) {
        for k in [0, 1] {
            for side in [0, 1] {
                let mut h = g.clone();
                let mut d = pair(&mut h, k);
                if c.id == 74793 {
                    // A Dinosaur spell with these linked faces exercises Jurassic Park's filter.
                    for f in &mut d {
                        if !f.card.card_types.contains(&Creature) {
                            f.card.card_types.push(Kindred);
                        }
                        f.card.subtypes.push(Subtype::Dinosaur);
                    }
                    register(&mut h, &d);
                }
                let grant = if c.id == 74793 { &c.faces[1] } else { &c.def };
                h.create_object_from_definition(grant, A, BF);
                let x = h.create_object_from_definition(&d[0], A, GY);
                creature(&mut h, "Ally", 2, 2);
                enemy(&mut h);
                budget(&mut h, &d[side]);
                let price = h.player(A).unwrap().mana_pool.total();
                for _ in 0..2 {
                    h.create_object_from_definition(&body().build(), A, GY);
                }
                assert!(offer(&h, x, side).is_none());
                h.create_object_from_definition(&body().build(), A, GY);
                let id = cast(&mut h, x, side, &mut Pick::default());
                assert_eq!(h.current_name(id).unwrap(), d[side].card.name);
                assert_eq!(h.exile.len(), 3);
                assert_eq!(h.object(id).unwrap().mana_spent_to_cast.total(), price);
            }
        }
        return;
    }
    let d = pair(&mut g, if c.id == 17310 { 2 } else { 0 });
    if c.id == 17310 {
        // A cheap sorcery Adventure still fails the instant restriction.
        let mut negative = g.clone();
        let pair = pair(&mut negative, 0);
        let card = negative.create_object_from_definition(&pair[0], A, L);
        let stable = negative.object(card).unwrap().stable_id;
        spell(&mut negative, &c.def, vec![]);
        pop(&mut negative);
        assert!(negative.stack.is_empty());
        let returned = negative.find_object_by_stable_id(stable).unwrap();
        assert_eq!(negative.object(returned).unwrap().zone, H);

        let h = g.create_object_from_definition(&d[0], A, L);
        let key = g.object(h).unwrap().stable_id;
        spell(&mut g, &c.def, vec![]);
        resolve(
            &mut g,
            &mut Pick {
                want: "Stomp",
                targets: vec![Target::Player(B)],
                ..Default::default()
            },
        );
        assert_eq!(
            g.stack.len(),
            1,
            "Bonecrusher destination {:?}",
            g.find_object_by_stable_id(key)
                .and_then(|id| g.object(id))
                .map(|o| o.zone)
        );
        assert_eq!(g.current_name(g.stack[0].object_id).unwrap(), "Stomp");
        return;
    }
    if c.id == 13756 {
        let id = g.create_object_from_definition(&d[0], B, H);
        let k = g.object(id).unwrap().stable_id;
        spell(&mut g, &c.def, vec![Target::Player(B)]);
        pop(&mut g);
        let ex = g.find_object_by_stable_id(k).unwrap();
        assert!(g.exile.contains(&ex));
        fund(&mut g, "2gg");
        cast(&mut g, ex, 1, &mut Pick::default());
        pop(&mut g);
        let face = g.find_object_by_stable_id(k).unwrap();
        assert!(g.exile.contains(&face));
        assert!(offer(&g, face, 0).is_some());
        g.turn.active_player = B;
        g.turn.priority_player = Some(B);
        g.player_mut(B).unwrap().mana_pool.add(ManaSymbol::Green, 2);
        assert!(
            !compute_legal_actions(&g, B)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==face))
        );
        return;
    }
    let s = g.create_object_from_definition(&c.def, A, BF);
    if c.id == 38692 {
        for i in [0, 3] {
            let mut h = g.clone();
            let d = pair(&mut h, i);
            let x = h.create_object_from_definition(&d[0], A, GY);
            if i == 3 {
                spell(&mut h, &body().build(), vec![]);
            }
            budget(&mut h, &d[0]);
            budget(&mut h, &d[1]);
            assert!(offer(&h, x, 0).is_none());
            let id = cast(&mut h, x, 1, &mut Pick::default());
            assert_eq!(h.current_name(id).unwrap(), d[1].card.name);
        }
        return;
    }
    let y = creature(&mut g, "Sacrifice", 1, 1);
    let x = g.create_object_from_definition(&d[0], A, if c.id == 40214 { GY } else { L });
    let key = g.object(x).unwrap().stable_id;
    if matches!(c.id, 10845 | 66555) {
        stage(&mut g, s, if c.id == 10845 { 2 } else { 0 }, vec![]);
        pop(&mut g);
    }
    budget(&mut g, &d[0]);
    budget(&mut g, &d[1]);
    let id = g.find_object_by_stable_id(key).unwrap();
    if c.id != 66555 {
        assert!(offer(&g, id, 0).is_none());
    }
    let cast_id = cast(&mut g, id, 1, &mut Pick::default());
    assert_eq!(g.current_name(cast_id).unwrap(), "Treats to Share");
    if c.id == 40214 {
        assert!(!g.battlefield.contains(&y));
        // Both graveyard-to-exile replacements may be offered (CR 616.1).
        // Exercise the Adventure replacement, not the first menu entry.
        resolve(&mut g, &mut Pick {
            want: "Exile this Adventure",
            ..Default::default()
        });
        let id = g.find_object_by_stable_id(key).unwrap();
        assert!(
            g.is_adventure_exiled(id),
            "zone {:?}, front offered {}",
            g.object(id).unwrap().zone,
            offer(&g, id, 0).is_some()
        );
        assert!(offer(&g, id, 0).is_some());
    }
}
fn omen(c: &Case) {
    let mut g = game();
    register(&mut g, &c.faces);
    let t = spell(&mut g, &body().build(), vec![]);
    if c.id == 55239 {
        g.create_object_from_definition(
            &real("johann-apprentice-sorcerer", "Johann, Apprentice Sorcerer"),
            A,
            BF,
        );
        let x = g.create_object_from_definition(&c.def, A, L);
        budget(&mut g, &c.faces[1]);
        assert!(offer(&g, x, 0).is_none());
        let id = cast(&mut g, x, 1, &mut Pick::default());
        assert_eq!(g.current_name(id).unwrap(), "Chilling Screech");
        return;
    }
    let x = g.create_object_from_definition(&c.def, A, H);
    let key = g.object(x).unwrap().stable_id;
    if c.id == 55233 {
        let eff = Effect::may_cast_matching_spell_without_paying_mana_cost(
            PlayerFilter::You,
            ObjectFilter::nonland(),
            H,
        );
        let mut dm = Pick {
            want: "Chilling Screech",
            targets: vec![Target::Object(t)],
            ..Default::default()
        };
        ironsmith::execute_effect(&mut g, &eff, &mut EffectContext::new(t, A, &mut dm)).unwrap();
        let id = g.stack.last().unwrap().object_id;
        assert_eq!(g.current_name(id).unwrap(), "Chilling Screech");
        assert_eq!(g.object(id).unwrap().mana_spent_to_cast.total(), 0);
        return;
    }
    budget(&mut g, &c.faces[1]);
    let id = cast(&mut g, x, 1, &mut Pick::default());
    if c.id == 55236 {
        let witness =
            g.create_object_from_definition(&real("psychogenic-probe", "Psychogenic Probe"), A, BF);
        g.push_to_stack(StackEntry::ability(
            witness,
            A,
            vec![Effect::copy_spell(ChooseSpec::SpecificObject(id))],
        ));
        pop(&mut g);
        let copy = g.stack.last().unwrap().object_id;
        let copy_key = g.object(copy).unwrap().stable_id;
        assert_ne!(copy_key, key);
        pop(&mut g);
        let moved = g.find_object_by_stable_id(copy_key).unwrap();
        assert_eq!(g.object(moved).unwrap().zone, L);
        queue(&mut g);
        assert!(
            g.stack
                .iter()
                .any(|e| e.object_id == witness && e.is_ability)
        );
        check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
        assert!(g.find_object_by_stable_id(copy_key).is_none());
    } else {
        pop(&mut g);
        let moved = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(moved).unwrap().zone, L);
        assert_eq!(g.current_name(moved).unwrap(), c.def.card.name);
    }
}
fn grave(c: &Case) {
    let mut g = game();
    register(&mut g, &c.faces);
    let adv = pair(&mut g, 0);
    if matches!(c.id, 39568 | 57404) {
        let p = if c.id == 39568 { B } else { A };
        let s = g.create_object_from_definition(&c.def, A, BF);
        let mut h = g.clone();
        let land = h.create_object_from_definition(&real("forest", "Forest"), p, BF);
        use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
        h.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                s,
                A,
                EffectTarget::Specific(land),
                Modification::SetCardTypes(vec![Land, Creature]),
            )
            .until(ironsmith::Until::EndOfTurn),
        );
        h.refresh_continuous_state().unwrap();
        assert!(h.current_is_creature(land));
        h.move_object_by_effect(land, GY).unwrap();
        queue(&mut h);
        assert!(h.stack.is_empty());
        let x = g.create_object_from_definition(&adv[0], p, S);
        let k = g.object(x).unwrap().stable_id;
        g.object_mut(x).unwrap().apply_definition_face(&adv[1]);
        g.push_to_stack(StackEntry::new(x, p).with_casting_method(CastingMethod::SplitOtherHalf));
        assert!(!g.current_is_creature(x));
        counter(&mut g, x);
        queue(&mut g);
        let dead = g.find_object_by_stable_id(k).unwrap();
        assert!(g.current_is_creature(dead));
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].object_id, s);
        return;
    }
    if c.id == 49012 {
        for faerie in [true, false] {
            let mut h = g.clone();
            let d = if faerie { &c.def } else { &adv[0] };
            h.create_object_from_definition(d, A, L);
            for _ in 0..3 {
                h.create_object_from_definition(&body().build(), A, L);
            }
            let x = h.create_object_from_definition(&c.def, A, H);
            fund(&mut h, "1u");
            cast(&mut h, x, 1, &mut Pick::default());
            pop(&mut h);
            assert_eq!(h.player(A).unwrap().hand.len(), usize::from(faerie));
            assert_eq!(
                h.player(A).unwrap().graveyard.len(),
                4 - usize::from(faerie)
            );
        }
        return;
    }
    let bad = g.create_object_from_definition(&adv[0], A, GY);
    if matches!(c.id, 2749 | 65965) {
        let good = g.create_object_from_definition(&real("shock", "Shock"), A, GY);
        let (s, p) = if c.id == 2749 {
            let s = g.create_object_from_definition(&c.def, A, S);
            g.object_mut(s).unwrap().apply_definition_face(&c.faces[1]);
            (s, c.faces[1].spell_effect.clone().unwrap())
        } else {
            let s = g.create_object_from_definition(&c.def, A, BF);
            (
                s,
                c.def
                    .abilities
                    .iter()
                    .find_map(|a| {
                        if let AbilityKind::Triggered(t) = &a.kind {
                            Some(t.effects.clone())
                        } else {
                            None
                        }
                    })
                    .unwrap(),
            )
        };
        let r = reqs(&g, &p, A, Some(s), None);
        assert_eq!(r.len(), 1);
        assert!(r[0].legal_targets.contains(&Target::Object(good)));
        assert!(!r[0].legal_targets.contains(&Target::Object(bad)));
        return;
    }
    if matches!(c.id, 14372 | 67118) {
        let x = g.create_object_from_definition(&c.def, A, H);
        fund(&mut g, if c.id == 14372 { "3uu" } else { "5uuu" });
        assert!(offer(&g, x, 0).is_none());
        if c.id == 14372 {
            let split = pair(&mut g, 1);
            g.create_object_from_definition(&split[0], A, GY);
            assert!(offer(&g, x, 0).is_none());
            fund(&mut g, "1");
        } else {
            g.create_object_from_definition(&real("shock", "Shock"), A, GY);
        }
        assert!(offer(&g, x, 0).is_some());
        return;
    }
    let split = pair(&mut g, 1);
    g.create_object_from_definition(&split[0], A, GY);
    match c.id {
        30036 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            assert_eq!(g.calculated_power(x), Some(1));
        }
        33553 => {
            spell(&mut g, &c.def, vec![]);
            pop(&mut g);
            assert_eq!(g.battlefield.len(), 1);
            assert_eq!(
                g.counter_count(g.battlefield[0], CounterType::PlusOnePlusOne),
                1
            );
        }
        15008 | 74266 => {
            let y = enemy(&mut g);
            let h = g.create_object_from_definition(&c.def, A, H);
            let x = g.move_object_by_effect(h, BF).unwrap();
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            q.entries.retain(|e| e.source == x);
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(
                &mut g,
                &mut q,
                &mut Pick {
                    targets: vec![Target::Object(y)],
                    ..Default::default()
                },
            )
            .unwrap();
            pop(&mut g);
            assert_eq!(g.damage_on(y), 1);
        }
        _ => unreachable!(),
    }
}
fn split(c: &Case) {
    let mut g = game();
    register(&mut g, &c.faces);
    if c.id == 23725 {
        let d = pair(&mut g, 1);
        let x = g.create_object_from_definition(&d[0], A, GY);
        let s = g.create_object_from_definition(&c.def, A, S);
        g.object_mut(s).unwrap().x_value = Some(6);
        let ts = vec![Target::Object(x), Target::Object(x)];
        let r = reqs(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
        assert_eq!(r.len(), 2);
        assert!(
            r.iter()
                .all(|a| a.legal_targets.contains(&Target::Object(x)))
        );
        let mut e = StackEntry::new(s, A).with_x(6);
        e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
        g.push_to_stack(e.with_targets(ts));
        resolve(
            &mut g,
            &mut Pick {
                want: "Threat",
                ..Default::default()
            },
        );
        assert_eq!(
            g.stack.len(),
            1,
            "stack {:?}",
            g.stack
                .iter()
                .map(|e| (e.object_id, g.current_name(e.object_id)))
                .collect::<Vec<_>>()
        );
        assert_eq!(g.current_name(g.stack[0].object_id).unwrap(), "Threat");
        return;
    }
    let x = g.create_object_from_definition(&c.def, A, H);
    budget(&mut g, &c.faces[0]);
    budget(&mut g, &c.faces[1]);
    if c.id == 25709 {
        let y = g.create_object_from_definition(&real("spitemare", "Spitemare"), A, BF);
        let other = enemy(&mut g);
        cast(
            &mut g,
            x,
            2,
            &mut Pick {
                targets: vec![Target::Object(y)],
                ..Default::default()
            },
        );
        pop(&mut g);
        assert!(g.is_phased_out(y));
        assert_eq!(g.damage_on(y), 4);
        assert_eq!(g.damage_on(other), 4);
        queue(&mut g);
        assert!(g.stack.iter().any(|e| e.object_id == y && e.is_ability));
        return;
    }
    if c.id == 46390 {
        spell(&mut g, &real("shock", "Shock"), vec![Target::Player(B)]);
    } else {
        let y = enemy(&mut g);
        let mut cs = CombatState::default();
        cs.attackers.push(AttackerInfo {
            creature: y,
            target: AttackTarget::Player(A),
        });
        g.combat = Some(cs);
        g.turn.active_player = B;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
    }
    assert!(offer(&g, x, 0).is_some());
    assert!(offer(&g, x, 2).is_none());
    if c.id == 74331 {
        g.combat = None;
        g.turn.active_player = A;
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
    }
    assert!(offer(&g, x, 1).is_some());
    assert!(offer(&g, x, 2).is_none());
}
fn tale(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, BF);
    let variable = c.id == 67486;
    let d = CardDefinitionBuilder::new(CardId::new(), "Spell")
        .card_types(vec![Sorcery])
        .mana_cost(if variable {
            ManaCost::from_symbols(vec![ManaSymbol::X, ManaSymbol::Red])
        } else {
            ManaCost::from_symbols(vec![ManaSymbol::Red])
        })
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build();
    let x = g.create_object_from_definition(&d, A, GY);
    let k = g.object(x).unwrap().stable_id;
    fund(&mut g, if variable { "2r" } else { "r" });
    stage(&mut g, s, usize::MAX, vec![Target::Object(x)]);
    for no in [true, false] {
        let mut h = g.clone();
        resolve(
            &mut h,
            &mut Pick {
                no,
                x: 2,
                ..Default::default()
            },
        );
        let original = h.find_object_by_stable_id(k).unwrap();
        assert!(h.exile.contains(&original));
        assert_eq!(h.stack.len(), usize::from(!no));
        if no {
            check_and_apply_sbas(&mut h, &mut TriggerQueue::new()).unwrap();
            assert_eq!(h.exile.len(), 1);
            assert!(offer(&h, original, 0).is_none());
        } else {
            let id = h.stack[0].object_id;
            assert_ne!(h.object(id).unwrap().stable_id, k);
            assert_eq!(
                h.object(id).unwrap().mana_spent_to_cast.total(),
                if variable { 3 } else { 1 }
            );
            if variable {
                assert_eq!(h.stack[0].x_value, Some(2));
            }
            pop(&mut h);
            assert_eq!(h.player(A).unwrap().life, 21);
        }
    }
}
fn machine(c: &Case) {
    for i in 0..3 {
        let mut g = game();
        let s = g.create_object_from_definition(&c.def, A, BF);
        let d = match i {
            0 => real("forest", "Forest"),
            1 => body().build(),
            _ => real("murder", "Murder"),
        };
        let x = g.create_object_from_definition(&d, A, L);
        let k = g.object(x).unwrap().stable_id;
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Draw);
        let mut q = TriggerQueue::new();
        ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack[0].object_id, s);
        resolve(
            &mut g,
            &mut Pick {
                no: true,
                ..Default::default()
            },
        );
        let y = g.find_object_by_stable_id(k).unwrap();
        assert_eq!(g.object(y).unwrap().zone, [BF, S, EX][i]);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "watch" => watch(c),
        "journey" => journey(c),
        "exiled" => exiled(c),
        "permission" => permission(c),
        "omen" => omen(c),
        "grave" => grave(c),
        "split" => split(c),
        "tale" => tale(c),
        "machine" => machine(c),
        _ => unreachable!(),
    }
}
