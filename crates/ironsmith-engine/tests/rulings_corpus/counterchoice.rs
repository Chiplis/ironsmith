//! Exercise eligibility separately from a choice made at resolution.
//! Use mixed counter kinds to distinguish multiplicity from distinct kinds.
use super::*;
use CounterType::{
    Charge, Experience, Loyalty, MinusOneMinusOne as M, Oil, PlusOnePlusOne as P, Poison,
};
use Target::Object as O;
use Zone::Battlefield as BF;
use ironsmith::{
    AbilityKind, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ObjectFilter,
    StackEntry, StaticAbility, Subtype, Target, TriggerEvent, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::{
        context::{
            BooleanContext, CountersContext, ProliferateContext, SelectObjectsContext,
            SelectOptionsContext,
        },
        specs::ProliferateResponse,
    },
    effects::ProliferateEffect,
    events::{BeginningOfUpkeepEvent, DamageEvent, DamageTarget, EventCause, SpellCastEvent},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    rules::state_based::apply_state_based_actions_with,
};
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Marker")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 8))
        .build()
}
fn slot(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&body(), p, BF)
}
fn put(g: &mut GameState, x: ObjectId, k: CounterType, n: u32) {
    g.add_counters(x, k, n).unwrap();
}
fn away(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Graveyard).unwrap();
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
}
fn setup(c: &Case) -> (GameState, ObjectId) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, BF);
    (g, s)
}
#[derive(Default)]
struct Picks {
    no: bool,
    x: Option<ObjectId>,
    exclude: Option<ObjectId>,
    calls: u32,
    options: usize,
    chooser: Option<PlayerId>,
    all: bool,
    own: bool,
}
impl DecisionMaker for Picks {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.chooser = Some(c.player);
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|v| v.legal)
            .map(|v| v.id)
            .collect();
        ids.sort_by_key(|z| Some(*z) != self.x);
        ids.truncate(c.min.max(1));
        ids
    }
    fn decide_counters(&mut self, _: &GameState, c: &CountersContext) -> Vec<(CounterType, u32)> {
        self.chooser = Some(c.player);
        let k = c
            .available_counters
            .iter()
            .find(|x| x.0 == Oil)
            .unwrap_or(&c.available_counters[0])
            .0;
        vec![(k, 1)]
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.options += 1;
        let contains = |s: &str| {
            c.options
                .iter()
                .find(|o| o.legal && o.description.to_lowercase().contains(s))
        };
        let selected = if contains("vigilance").is_some() && contains("reach").is_some() {
            contains(if self.options % 2 == 1 {
                "reach"
            } else {
                "vigilance"
            })
        } else if contains("remove").is_some() && contains("put").is_some() {
            contains(if self.options % 2 == 0 || self.no {
                "remove"
            } else {
                "put"
            })
        } else {
            contains("oil")
        };
        if let Some(o) = selected {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_proliferate(&mut self, _: &GameState, c: &ProliferateContext) -> ProliferateResponse {
        self.calls += 1;
        let eligible = |x| c.eligible_permanents.iter().any(|v| v.0 == x);
        if let Some(x) = self.x {
            assert!(eligible(x));
        }
        if let Some(x) = self.exclude {
            assert!(!eligible(x));
        }
        if self.all {
            for p in [A, B] {
                assert!(c.eligible_players.iter().any(|v| v.0 == p));
            }
        }
        ProliferateResponse {
            permanents: if self.no {
                vec![]
            } else {
                self.x.into_iter().collect()
            },
            players: if self.all && !self.no {
                vec![if self.own { A } else { B }]
            } else {
                vec![]
            },
        }
    }
}
fn done(g: &mut GameState, dm: &mut Picks) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn resolve(g: &mut GameState) {
    done(g, &mut Picks::default())
}
fn queue(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, n: usize) {
    q.entries.retain(|t| t.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn fire(g: &mut GameState, s: ObjectId, n: usize) {
    let q = queue(g);
    stack(g, q, s, n);
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>, m: Option<Vec<usize>>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let r = reqs(
        g,
        c.def.spell_effect.as_ref().unwrap(),
        A,
        Some(id),
        m.as_deref(),
    );
    let mut e = StackEntry::new(id, A).with_chosen_modes(m);
    if matches!(c.id, 71032 | 71033) {
        let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
        paid.pay_times(0, 1);
        g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
        e = e.with_optional_costs_paid(paid);
    }
    e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e);
}
fn ability(g: &mut GameState, s: ObjectId, tr: bool, which: usize, ts: Vec<Target>) -> Vec<Target> {
    let (idx, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(a) if tr => Some((i, a.effects)),
            AbilityKind::Activated(a) if !tr => Some((i, a.effects)),
            _ => None,
        })
        .nth(which)
        .unwrap();
    let r = reqs(g, &p, A, Some(s), None);
    let mut e = StackEntry::ability(s, A, p).with_ability_index(idx);
    e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e);
    r.into_iter().flat_map(|v| v.legal_targets).collect()
}
fn optional(c: &Case) {
    let (mut g, s) = setup(c);
    if c.id != 49774 {
        let x = slot(&mut g, B);
        assert!(g.attach_object_to_target(s, ironsmith::object::AttachmentTarget::Object(x)));
    }
    let k = match c.id {
        3118 => CounterType::Arrow,
        23447 => CounterType::Infection,
        43341 => CounterType::Growth,
        50287 => CounterType::Page,
        _ => CounterType::Fuse,
    };
    for (no, n) in [(true, 0), (false, 1), (true, 1)] {
        let ev =
            TriggerEvent::new_with_provenance(BeginningOfUpkeepEvent::new(A), Default::default());
        let mut q = TriggerQueue::new();
        q.entries.extend(ironsmith::check_triggers(&g, &ev));
        stack(&mut g, q, s, 1);
        done(
            &mut g,
            &mut Picks {
                no,
                ..Default::default()
            },
        );
        assert_eq!(g.counter_count(s, k), n);
        assert!(g.stack.is_empty());
        g.turn.turn_number += 1;
    }
}
fn experience(c: &Case) {
    let (mut g, s) = setup(c);
    g.add_player_counters_with_source(A, Poison, 2, None, None)
        .unwrap();
    if matches!(c.id, 41748 | 22316) {
        if c.id == 41748 {
            let x = slot(&mut g, A);
            away(&mut g, x);
        } else {
            let x = g.create_object_from_definition(&body(), A, Zone::Hand);
            g.move_object_by_effect(x, BF).unwrap();
        }
        fire(&mut g, s, 1);
    } else {
        let ty = match c.id {
            15616 => CardType::Enchantment,
            35824 => CardType::Creature,
            _ => CardType::Instant,
        };
        let mut d = body();
        d.card.card_types = vec![ty];
        d.card.mana_cost = Some(ManaCost::from_generic(5));
        let x = g.create_object_from_definition(&d, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(x, A));
        let ev = TriggerEvent::new_with_provenance(
            SpellCastEvent::from_completed_cast(x, A, Zone::Hand, &g),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        q.entries.extend(ironsmith::check_triggers(&g, &ev));
        stack(&mut g, q, s, 1);
    }
    resolve(&mut g);
    assert_eq!(g.players[0].counter_count(Experience), 1);
    assert_eq!(g.players[0].counter_count(Poison), 2);
    assert_eq!(g.counter_count(s, Experience), 0);
}
fn find(e: &Effect) -> Option<Effect> {
    if e.downcast_ref::<ProliferateEffect>().is_some() {
        return Some(e.clone());
    }
    let mut out = None;
    e.visit_child_effects(&mut |child| {
        if out.is_none() {
            out = find(child)
        }
    });
    out
}
fn spread(c: &Case) {
    for no in [false, true] {
        let mut g = game();
        let own = c.id == 75410;
        let x = slot(&mut g, if own { A } else { B });
        let y = slot(&mut g, A);
        put(&mut g, x, Charge, 2);
        put(&mut g, x, Oil, 1);
        put(&mut g, y, P, 2);
        let exile = g.create_object_from_definition(&body(), A, Zone::Exile);
        put(&mut g, exile, CounterType::Time, 3);
        for p in [A, B] {
            for k in [Poison, Experience] {
                g.add_player_counters_with_source(p, k, 1, None, None)
                    .unwrap();
            }
        }
        let s = g.create_object_from_definition(
            &c.def,
            A,
            if c.def.spell_effect.is_some() {
                Zone::Stack
            } else {
                BF
            },
        );
        let mut dm = Picks {
            own,
            x: Some(x),
            exclude: Some(exile),
            all: true,
            no,
            ..Default::default()
        };
        let e = if matches!(c.id, 21933 | 24373 | 65704 | 72632 | 75410) {
            Effect::proliferate(1)
        } else {
            let spells = c
                .def
                .spell_effect
                .iter()
                .flat_map(|p| p.flattened_default_effects());
            let ab = c.def.abilities.iter().flat_map(|a| match &a.kind {
                AbilityKind::Activated(a) => a.effects.flattened_default_effects(),
                AbilityKind::Triggered(a) => a.effects.flattened_default_effects(),
                _ => &[],
            });
            spells
                .chain(ab)
                .find_map(find)
                .expect("compiled proliferate instruction")
        };
        if c.id == 21933 {
            for _ in 0..6 {
                g.create_object_from_definition(&body(), A, Zone::Library);
            }
            spell(&mut g, c, vec![], None);
        } else {
            g.push_to_stack(StackEntry::ability(s, A, vec![e]));
        }
        done(&mut g, &mut dm);
        assert!(dm.calls > 0);
        let extra = if no {
            0
        } else if own {
            2 * dm.calls
        } else {
            dm.calls
        };
        assert_eq!(g.counter_count(x, Charge), 2 + extra);
        assert_eq!(g.counter_count(x, Oil), 1 + extra);
        assert_eq!(g.counter_count(y, P), 2);
        assert_eq!(g.counter_count(exile, CounterType::Time), 3);
        assert_eq!(
            g.players[usize::from(!own)].counter_count(Poison),
            1 + extra
        );
        assert_eq!(g.players[usize::from(own)].counter_count(Poison), 1);
        if c.id == 65704 {
            assert_eq!(dm.calls, 2);
        }
        if c.id == 72632 {
            fire(&mut g, s, 1);
        }
        if c.id == 75410 {
            assert_eq!(g.players[0].counter_count(Experience), 1 + extra);
        }
    }
}
fn sequence(c: &Case) {
    let mut g = game();
    if c.id == 62569 {
        g.create_object_from_definition(&body(), A, Zone::Library);
        spell(&mut g, c, vec![], None);
        resolve(&mut g);
        assert_eq!(g.players[0].hand.len(), 1);
        return;
    }
    let x = slot(&mut g, A);
    let mut dm = Picks {
        x: Some(x),
        ..Default::default()
    };
    if c.id == 49311 {
        let s = g.create_object_from_definition(&c.def, A, BF);
        g.remove_summoning_sickness(s);
        assert!(
            ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
        );
        return;
    }
    if c.id == 8731 {
        let y = slot(&mut g, B);
        put(&mut g, x, Charge, 1);
        spell(&mut g, c, vec![O(y)], Some(vec![0, 0, 1]));
        away(&mut g, y);
        done(&mut g, &mut dm);
        assert_eq!(g.counter_count(x, Charge), 1);
        assert_eq!(dm.calls, 0);
        return;
    }
    if matches!(c.id, 71032 | 71033) {
        put(&mut g, x, M, 1);
        spell(&mut g, c, vec![O(x)], Some(vec![0, 1]));
    } else {
        let s = g.create_object_from_definition(&c.def, A, BF);
        if c.id == 76383 {
            put(&mut g, x, P, 3);
            put(&mut g, x, M, 1);
            sba(&mut g);
            assert_eq!(g.counter_count(x, M), 0);
            ability(&mut g, s, false, 1, vec![]);
        } else {
            if c.id == 64704 {
                put(&mut g, x, M, 1);
                assert!(
                    g.attach_object_to_target(s, ironsmith::object::AttachmentTarget::Object(x))
                );
            } else {
                put(&mut g, x, M, 1);
            }
            let src = if c.id == 64704 { x } else { s };
            let ev = TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    src,
                    DamageTarget::Player(B),
                    2,
                    true,
                    EventCause::combat_damage(src),
                ),
                Default::default(),
            );
            let mut q = TriggerQueue::new();
            q.entries.extend(ironsmith::check_triggers(&g, &ev));
            stack(&mut g, q, s, 1);
        }
    }
    done(&mut g, &mut dm);
    assert_eq!(dm.calls, 1);
    assert_eq!(
        g.counter_count(x, P),
        match c.id {
            9240 => 0,
            76383 => 3,
            _ => 2,
        }
    );
    assert_eq!(g.counter_count(x, M), if c.id == 76383 { 0 } else { 2 });
    sba(&mut g);
    if matches!(c.id, 64704 | 71032 | 71033) {
        assert_eq!(g.counter_count(x, P) + g.counter_count(x, M), 0);
    }
}
fn forbidden(c: &Case) {
    let mut g = game();
    let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let key = g.object(hand).unwrap().stable_id;
    let step = g
        .move_object_with_etb_processing_with_initial_counters_with_dm(
            hand,
            BF,
            vec![(P, 1), (Oil, 1)],
            &mut First,
        )
        .unwrap();
    assert!(!step.pending && step.programs.is_empty());
    let s = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&s));
    let other = slot(&mut g, A);
    for k in [P, Oil, Charge, M] {
        assert_eq!(g.counter_count(s, k), 0);
        g.push_to_stack(StackEntry::ability(
            other,
            A,
            vec![Effect::put_counters(
                k,
                1,
                ChooseSpec::All(ObjectFilter::creature().in_zone(BF)),
            )],
        ));
        resolve(&mut g);
        assert_eq!(g.counter_count(s, k), 0);
        assert_eq!(g.counter_count(other, k), 1);
    }
}
fn targets(c: &Case) {
    for marked in [true, false] {
        let (mut g, s) = setup(c);
        let x = slot(&mut g, B);
        let y = slot(&mut g, A);
        if marked {
            put(&mut g, x, Oil, 1);
            if c.id != 52350 {
                put(&mut g, x, Charge, 1);
            }
        }
        if c.id == 53095 {
            away(&mut g, s);
            g.create_object_from_definition(&body(), A, Zone::Library);
            spell(&mut g, c, vec![O(x)], None);
            resolve(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
            continue;
        }
        let restricted = matches!(c.id, 31826 | 52350 | 52351);
        if restricted && !marked {
            // No legal target here. Check targeting without attempting an illegal activation.
            let effects = g
                .current_abilities(s)
                .unwrap()
                .into_iter()
                .find_map(|a| match a.kind {
                    AbilityKind::Activated(t) => Some(t.effects),
                    _ => None,
                })
                .unwrap();
            let requirements = reqs(&g, &effects, A, Some(s), None);
            assert_eq!(requirements.len(), 1);
            assert!(!requirements[0].legal_targets.contains(&O(x)));
            assert!(!requirements[0].legal_targets.contains(&O(y)));
            continue;
        }
        let legal = ability(&mut g, s, matches!(c.id, 23407 | 44061), 0, vec![O(x)]);
        assert_eq!(legal.contains(&O(x)), !restricted || marked);
        assert_eq!(legal.contains(&O(y)), !restricted);
        if c.id == 44061 {
            assert!(!legal.contains(&Target::Player(A)));
            assert!(legal.contains(&Target::Player(B)));
        }
        if c.id == 52350 {
            g.remove_counters(x, Oil, 1, None, None).unwrap();
        }
        let mut dm = Picks::default();
        done(&mut g, &mut dm);
        if matches!(c.id, 31826 | 52351) {
            assert!(!g.battlefield.contains(&x));
        } else if c.id == 52350 {
            assert!(g.battlefield.contains(&x));
        } else if marked {
            assert_eq!(g.counter_count(x, Oil), 0);
            assert_eq!(g.counter_count(x, Charge), u32::from(c.id != 44061));
        }
    }
}
fn transfer(c: &Case) {
    let (mut g, s) = setup(c);
    let x = slot(&mut g, A);
    let y = if c.id == 44938 {
        g.create_object_from_definition(&real("Forest"), A, BF)
    } else {
        slot(&mut g, A)
    };
    if c.id == 8506 {
        put(&mut g, x, CounterType::Shield, 2);
        ability(&mut g, s, true, 0, vec![]);
        resolve(&mut g);
        assert_eq!(
            g.counter_count(s, P) + g.counter_count(s, CounterType::Shield),
            1
        );
        return;
    }
    match c.id {
        11875 | 22892 => {
            away(&mut g, s);
            spell(
                &mut g,
                c,
                if c.id == 11875 {
                    vec![O(x)]
                } else {
                    vec![O(x), O(y)]
                },
                None,
            );
        }
        4523 => {
            ability(&mut g, s, true, 0, vec![O(y)]);
        }
        38299 | 44938 | 44940 => {
            let legal = ability(
                &mut g,
                s,
                false,
                usize::from(c.id != 38299),
                vec![O(x), O(y)],
            );
            assert!(legal.contains(&O(x)) && legal.contains(&O(y)));
        }
        _ => {
            ability(&mut g, s, c.id != 26863, 0, vec![O(x)]);
        }
    }
    // Choose only now, after resolution responses have placed new kinds.
    put(&mut g, x, Oil, 2);
    if !matches!(c.id, 4523 | 11875) {
        put(&mut g, x, Charge, 3);
    }
    resolve(&mut g);
    let values = |id| [Oil, Charge].map(|k| g.counter_count(id, k));
    match c.id {
        4523 => assert_eq!(values(y), [1, 0]),
        11875 => assert_ne!(values(x)[0], 2),
        22892 => {
            assert_eq!(values(x), [0, 0]);
            assert_eq!(values(y), [2, 3]);
        }
        26863 => assert_eq!(values(x), [4, 6]),
        18331 | 51165 => assert!(matches!(values(x), [3, 2] | [1, 4]), "{:?}", values(x)),
        _ => {
            assert_eq!(values(x), [1, 3]);
            assert_eq!(values(y), [1, 0]);
        }
    }
}
fn different(c: &Case) {
    if matches!(c.id, 34311 | 34312) {
        let mut g = game();
        if c.id == 34311 {
            g.create_object_from_definition(&real("Parallel Lives"), A, BF);
        }
        spell(&mut g, c, vec![], None);
        let mut dm = Picks::default();
        done(&mut g, &mut dm);
        let n = if c.id == 34311 { 4 } else { 2 };
        let counts = [CounterType::Reach, CounterType::Vigilance].map(|k| {
            g.battlefield
                .iter()
                .filter(|&&x| g.counter_count(x, k) == 1)
                .count()
        });
        assert_eq!(counts, [n / 2, n / 2]);
        assert_eq!(dm.options, n);
        return;
    }
    let (mut g, s) = setup(c);
    if c.id == 31820 {
        let x = slot(&mut g, B);
        let y = slot(&mut g, B);
        ability(&mut g, s, true, 0, vec![Target::Player(B)]);
        let mut dm = Picks {
            x: Some(y),
            ..Default::default()
        };
        done(&mut g, &mut dm);
        assert_eq!(dm.chooser, Some(B));
        assert_eq!(g.counter_count(y, CounterType::Deathtouch), 1);
        assert_eq!(g.counter_count(x, CounterType::Deathtouch), 0);
        return;
    }
    let mut d = body();
    d.card.card_types = if c.id == 24780 {
        vec![CardType::Land]
    } else {
        vec![CardType::Creature, CardType::Planeswalker]
    };
    let h = g.create_object_from_definition(&d, A, Zone::Hand);
    g.set_as_commander(h, A);
    let x = g.move_object_by_effect(h, BF).unwrap();
    let old = g.counter_count(x, Loyalty);
    ability(
        &mut g,
        s,
        c.id >= 66273,
        usize::from(c.id < 66273),
        vec![O(x)],
    );
    resolve(&mut g);
    let n = u32::from(c.id != 24780);
    assert_eq!(g.counter_count(x, P), n);
    assert_eq!(g.counter_count(x, Loyalty), old + n);
}
fn total(c: &Case) {
    let (mut g, s) = setup(c);
    let x = if c.id == 36896 { s } else { slot(&mut g, A) };
    if c.id != 48073 {
        put(&mut g, x, P, 2);
        put(&mut g, x, Oil, 1);
    }
    let n = match c.id {
        48072 => {
            put(&mut g, x, M, 1);
            sba(&mut g);
            assert_eq!(g.counter_count(x, M), 0);
            2
        }
        48073 => 0,
        _ => 3,
    };
    for _ in 0..5 {
        g.create_object_from_definition(&body(), A, Zone::Library);
    }
    if matches!(c.id, 48072..=48074) {
        away(&mut g, s);
        spell(&mut g, c, vec![O(x)], None);
        resolve(&mut g);
        assert_eq!(g.players[0].hand.len(), n);
        assert_eq!(g.players[0].life, 20 - n as i32);
        assert!(!g.battlefield.contains(&x));
        return;
    }
    if c.id == 45363 {
        g.push_to_stack(StackEntry::ability(
            s,
            A,
            vec![Effect::move_to_zone(
                ChooseSpec::All(ObjectFilter::creature().in_zone(BF)),
                Zone::Graveyard,
                false,
            )],
        ));
        resolve(&mut g);
    } else {
        away(&mut g, x);
    }
    fire(&mut g, s, 1);
    resolve(&mut g);
    if matches!(c.id, 45363 | 45365) {
        assert_eq!(g.players[0].hand.len(), 1);
        assert_eq!(g.players[0].life, 19);
    } else {
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&id| g.object(id).unwrap().kind == ironsmith::ObjectKind::Token)
                .count(),
            n
        );
    }
}
fn count(c: &Case) {
    for k in [Charge, Oil, CounterType::Time] {
        let (mut g, s) = setup(c);
        let x = slot(&mut g, A);
        let y = slot(&mut g, B);
        let z = slot(&mut g, A);
        g.remove_summoning_sickness(s);
        g.remove_summoning_sickness(x);
        g.remove_summoning_sickness(y);
        let attack = |g: &GameState, t| ironsmith::can_attack(g.object(t).unwrap(), g);
        let block = |g: &GameState, a, b| {
            ironsmith::can_block(g.object(a).unwrap(), g.object(b).unwrap(), g)
        };
        match c.id {
            4829 => {
                put(&mut g, x, k, 1);
                assert!(!attack(&g, s));
                put(&mut g, if k == Oil { x } else { z }, Charge, 1);
                g.refresh_continuous_state().unwrap();
                assert!(attack(&g, s));
            }
            11890 | 11893 | 11908 | 11912 => {
                assert_eq!(g.counter_count(s, CounterType::PlusOnePlusZero), 0);
                assert!(attack(&g, s));
                assert!(block(&g, y, s));
            }
            30117 => {
                away(&mut g, s);
                put(&mut g, x, k, 1);
                spell(&mut g, c, vec![], None);
                resolve(&mut g);
                assert_eq!(g.current_power(x), Some(2));
                assert_eq!(g.current_power(y), Some(0));
            }
            30731 => {
                for n in 1..=10 {
                    put(&mut g, s, k, 1);
                    g.refresh_continuous_state().unwrap();
                    assert_eq!(g.current_has_subtype(s, Subtype::Angel), n >= 5);
                    assert_eq!(g.current_has_subtype(s, Subtype::God), n >= 10);
                    assert_eq!(g.object_has_ability(s, &StaticAbility::flying()), n >= 5);
                }
            }
            37706 => {
                assert!(block(&g, x, y));
                put(&mut g, y, k, 1);
                g.refresh_continuous_state().unwrap();
                g.update_cant_effects();
                assert!(!block(&g, x, y));
                g.turn.active_player = B;
                assert!(!attack(&g, y));
            }
            54229 => {
                put(&mut g, x, k, 1);
                g.refresh_continuous_state().unwrap();
                let a = ironsmith::compute_legal_actions(&g, A).unwrap();
                for t in [x, z] {
                    assert_eq!(
                        a.iter().any(
                            |v| matches!(v,LegalAction::ActivateManaAbility{source,..}if *source==t)
                        ),
                        t == x
                    );
                }
            }
            67528 => {
                put(&mut g, x, k, 1);
                put(&mut g, y, k, 1);
                for id in [x, y, z] {
                    g.tap(id);
                }
                ability(&mut g, s, true, 1, vec![]);
                resolve(&mut g);
                assert!(!g.is_tapped(x) && g.is_tapped(y) && g.is_tapped(z));
            }
            _ => unreachable!(),
        }
    }
}
fn gift(c: &Case) {
    let mut g = game();
    let x = slot(&mut g, A);
    let y = g.create_object_from_definition(&real("Sol Ring"), A, BF);
    put(&mut g, y, P, 1);
    if c.id == 38769 {
        put(&mut g, x, M, 1);
    }
    if c.id == 38766 {
        g.create_object_from_definition(&real("Hardened Scales"), A, BF);
    }
    spell(&mut g, c, vec![O(x)], None);
    resolve(&mut g);
    assert_eq!(g.counter_count(x, P), if c.id == 38766 { 4 } else { 2 });
    assert_eq!(g.counter_count(y, P), 1);
    sba(&mut g);
    if c.id == 38769 {
        assert_eq!(g.counter_count(x, P), 1);
        assert_eq!(g.counter_count(x, M), 0);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "optional" => optional(c),
        "experience" => experience(c),
        "proliferate" | "shared:proliferate" => spread(c),
        "sequence" => sequence(c),
        "no-counters" => forbidden(c),
        "targets" => targets(c),
        "transfer" => transfer(c),
        "different" => different(c),
        "total" => total(c),
        "count" => count(c),
        "gift" => gift(c),
        _ => unreachable!(),
    }
}
