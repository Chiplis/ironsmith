//! Test overlap, exact cardinality, and non-membership separately.
use super::*;
use ironsmith::{
    CardType::{Creature, Instant},
    ChooseSpec, Color, ColorSet as Cs, DecisionMaker, ManaCost, ManaSymbol, StackEntry, Target,
    TriggerEvent, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{SelectFirstDecisionMaker as First, calculate_effective_mana_cost},
    decisions::context::{BooleanContext, ColorsContext, OrderContext, TargetsContext},
    events::{BeginningOfUpkeepEvent, SpellCastEvent},
    game_loop::{
        compute_legal_targets, extract_target_requirements_from_program_with_modes as reqs,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const W: Cs = Cs::WHITE;
const U: Cs = Cs::BLUE;
const K: Cs = Cs::BLACK;
const R: Cs = Cs::RED;
const G: Cs = Cs::GREEN;
const N: Cs = Cs::COLORLESS;
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn body(cs: Cs) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Chromatic witness")
        .card_types(vec![Creature])
        .color_indicator(cs)
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
fn unit(g: &mut GameState, p: PlayerId, cs: Cs) -> ObjectId {
    g.create_object_from_definition(&body(cs), p, Zone::Battlefield)
}
fn recolor(g: &mut GameState, id: ObjectId, cs: Cs) {
    let source = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            source,
            A,
            EffectTarget::Specific(id),
            Modification::SetColors(cs),
        )
        .until(Until::EndOfTurn),
    );
    refresh(g);
    assert_eq!(g.current_colors(id), Some(cs));
}
fn legal(g: &GameState, x: ObjectId, s: ObjectId) -> bool {
    compute_legal_targets(
        g,
        &ChooseSpec::target_permanent(),
        g.current_controller(s).unwrap(),
        Some(s),
    )
    .contains(&Target::Object(x))
}
fn blocks(g: &GameState, x: ObjectId, b: ObjectId) -> bool {
    ironsmith::can_block(g.object(x).unwrap(), g.object(b).unwrap(), g)
}
fn spell(g: &mut GameState, c: &Case, t: Option<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(id, A);
    e.targets = t.into_iter().collect();
    if c.name == "Brightflame" {
        g.object_mut(id).unwrap().x_value = Some(2);
        e = e.with_x(2);
    }
    g.push_to_stack(e);
}
#[derive(Default)]
struct Choices {
    reverse: bool,
    ordered: usize,
    split: bool,
    n: usize,
    focus: Option<ObjectId>,
}
impl DecisionMaker for Choices {
    fn decide_options(&mut self, g: &GameState, c: &ironsmith::decisions::context::SelectOptionsContext) -> Vec<usize> {
        // A single chosen color is presented as a typed option menu.
        if let Some(blue) = c.options.iter().find(|o| o.legal && o.description == "Blue") {
            return vec![blue.index];
        }
        First.decide_options(g, c)
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        self.ordered = c.items.len();
        let mut ids: Vec<_> = c.items.iter().map(|x| x.0).collect();
        if self.reverse {
            ids.reverse();
        }
        ids
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        vec![Color::Blue; c.count as usize]
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        let legal = &c.requirements[0].legal_targets;
        if let Some(x) = self.focus {
            assert!(legal.contains(&Target::Object(x)));
            return vec![Target::Object(x)];
        }
        self.n += 1;
        let target = Target::Player(if self.split && self.n == 2 { B } else { A });
        if legal.contains(&target) {
            return vec![target];
        }
        First.decide_targets(g, c)
    }
}
fn done(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Choices::default())
        .unwrap()
        .expect_complete();
    refresh(g);
}
fn globals(c: &Case) {
    let mut g = game();
    let (a, b) = match c.id {
        38369 => (R, W),
        13969 => (K, G),
        _ => (G, W),
    };
    let xs = [N, a, b, a.union(b)].map(|v| unit(&mut g, A, v));
    let other = unit(&mut g, B, a.union(b));
    let good = if c.id == 192 { K } else { R };
    let red = unit(&mut g, A, good);
    let blue = unit(&mut g, B, U);
    for t in [xs[3], other] {
        assert!(legal(&g, t, red));
    }
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    refresh(&mut g);
    match c.id {
        192 | 193 => {
            for t in [xs[3], other] {
                assert!(!legal(&g, t, red));
                assert!(legal(&g, t, blue))
            }
        }
        15416 => {
            for t in xs.into_iter().chain([other, blue]) {
                assert_eq!(g.current_colors(t), Some(K))
            }
        }
        _ => {
            for (i, x) in xs.into_iter().enumerate() {
                let bonus = if c.id == 38369 {
                    ((i & 1) as i32, (i >> 1) as i32)
                } else {
                    let n = i.count_ones() as i32;
                    (n, n)
                };
                assert_eq!(
                    (g.current_power(x), g.current_toughness(x)),
                    (Some(2 + bonus.0), Some(6 + bonus.1))
                );
            }
            assert_eq!(g.current_power(other), Some(2));
        }
    }
}
fn radiance(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, B, K);
    let group = [
        (A, G),
        (B, W),
        (B, G.union(W)),
        (A, R.union(W)),
        (B, K.union(G)),
        (A, N),
        (B, K),
        (B, R),
    ]
    .map(|(p, cs)| unit(&mut g, p, cs));
    let blue = unit(&mut g, A, U);
    if c.name == "Bathe in Light" {
        let mut h = g.clone();
        let witness = group[0];
        assert!(legal(&h, witness, blue));
        let source = h.new_object_id();
        h.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                source,
                A,
                EffectTarget::Specific(witness),
                Modification::AddAbility(ironsmith::StaticAbility::protection(
                    ironsmith::ability::ProtectionFrom::Color(U),
                )),
            )
            .until(Until::EndOfTurn),
        );
        refresh(&mut h);
        assert!(
            !legal(&h, witness, blue),
            "control with explicit protection from blue"
        );
    }
    spell(&mut g, c, Some(Target::Object(x)));
    recolor(&mut g, x, G.union(W));
    done(&mut g);
    if c.id == 32747 {
        recolor(&mut g, group[0], R);
        recolor(&mut g, group[7], W);
    }
    for (i, y) in group.into_iter().chain([x]).enumerate() {
        let hit = i < 5 || i == 8;
        match c.name.as_str() {
            "Bathe in Light" => assert_eq!(
                legal(&g, y, blue),
                !hit,
                "witness {i}, protection abilities {:?}",
                g.current_abilities(y)
                    .unwrap()
                    .iter()
                    .filter_map(|a| match &a.kind {
                        ironsmith::AbilityKind::Static(k) => k.protection_from(),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            ),
            "Incite Hysteria" => assert_eq!(blocks(&g, blue, y), !hit, "witness {i}"),
            _ => assert_eq!(g.damage_on(y), if hit { 2 } else { 0 }, "witness {i}"),
        }
    }
}
fn sweep(c: &Case) {
    let mut g = game();
    let attacker = unit(&mut g, A, R);
    let colors = [N, U, W, U.union(W), K.union(G), G, K];
    let xs = colors.map(|cs| unit(&mut g, B, cs));
    let land = if c.id == 52270 {
        ("hallowed-fountain", "Hallowed Fountain")
    } else {
        ("island", "Island")
    };
    let d = subject(&json!({"route":land.0,"faces":[land.1]})).remove(0);
    let l = g.create_object_from_definition(&d, B, Zone::Battlefield);
    assert_eq!(g.current_colors(l), Some(N));
    let ts = [N, U.union(W)].map(|cs| {
        let mut d = body(cs);
        d.card.is_token = true;
        g.create_object_from_definition(&d, A, Zone::Battlefield)
    });
    spell(&mut g, c, (c.id == 20223).then_some(Target::Player(B)));
    done(&mut g);
    assert!(g.battlefield.contains(&l));
    let here = |x| g.battlefield.contains(&x);
    match c.id {
        1640..=1644 => {
            assert_eq!(
                xs.map(here),
                [true, false, false, false, false, false, false]
            );
            assert_eq!(ts.map(here), [true, false]);
            assert!(!here(attacker));
        }
        52270 => assert_eq!(xs.map(here), [true, true, true, false, false, true, true]),
        33552 => assert_eq!(
            xs.map(here),
            [false, true, false, true, false, false, false]
        ),
        6924 => assert_eq!(
            xs.map(|x| g.is_tapped(x)),
            [true, true, false, false, true, true, true]
        ),
        21667 | 20223 => {
            assert_eq!(xs.map(|x| g.damage_on(x)), [0, 1, 1, 1, 0, 0, 0]);
            if c.id == 20223 {
                let late = unit(&mut g, B, U);
                refresh(&mut g);
                assert_eq!(g.damage_on(late), 0);
                for t in xs.into_iter().chain([late]) {
                    assert!(!blocks(&g, attacker, t));
                }
                assert_eq!(g.damage_on(ts[1]), 0);
            }
        }
        35734 => assert_eq!(xs.map(|x| g.damage_on(x)), [1, 1, 1, 1, 1, 2, 0]),
        _ => {
            assert_eq!(
                xs.map(|x| blocks(&g, attacker, x)),
                [true, false, false, true, true, false, false]
            );
            let late = unit(&mut g, B, W);
            recolor(&mut g, xs[1], U.union(G));
            assert!(!blocks(&g, attacker, late));
            assert!(blocks(&g, attacker, xs[1]));
        }
    }
}
fn predicate(c: &Case) {
    for flip in [false, true] {
        let mut g = game();
        let [n, u, ug] = [N, U, U.union(G)].map(|v| unit(&mut g, A, v));
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let modes = [0usize];
        let requirements = reqs(
            &g,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(s),
            (c.id == 63680).then_some(modes.as_slice()),
        );
        let legal = [n, u, ug].map(|x| requirements[0].legal_targets.contains(&Target::Object(x)));
        match c.id {
            60917 => assert_eq!(legal, [true, true, false]),
            60920 => {
                assert_eq!(legal, [true; 3]);
                if !flip {
                    recolor(&mut g, u, W);
                }
                let mut e = StackEntry::new(s, A);
                e.targets = vec![Target::Object(u)];
                g.push_to_stack(e);
                recolor(&mut g, u, if flip { W } else { U });
                done(&mut g);
                assert_eq!(g.battlefield.contains(&u), !flip)
            }
            _ => assert_eq!(legal, [false, true, false]),
        }
    }
}
fn trigger(c: &Case) {
    let colors = match c.id {
        2815 | 42341 | 67848 => W.union(U),
        15911 => W.union(K),
        20273 => K.union(R),
        43348 => G.union(U),
        55515 => W.union(G),
        65447 => R.union(G),
        68488 => U.union(R),
        7244 => G.union(K),
        _ => U.union(K),
    };
    let mut order = None;
    let mut destroyed = 0;
    for reverse in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let witness = unit(&mut g, A, N);
        let mut q = TriggerQueue::new();
        let mut dm = Choices {
            reverse,
            split: c.id == 11490 && reverse,
            focus: (c.id == 15911).then_some(witness),
            ..Default::default()
        };
        if c.id == 7244 {
            if reverse {
                unit(&mut g, A, G);
                unit(&mut g, A, K);
            } else {
                unit(&mut g, A, colors);
            }
            q.entries.extend(ironsmith::check_triggers(
                &g,
                &TriggerEvent::new_with_provenance(
                    BeginningOfUpkeepEvent::new(A),
                    Default::default(),
                ),
            ));
        } else if c.id == 17188 {
            let hand = g.create_object_from_definition(&body(colors), A, Zone::Hand);
            let step = g
                .move_object_with_etb_processing_with_dm(hand, Zone::Battlefield, &mut First)
                .unwrap();
            assert!(!step.pending && step.programs.is_empty());
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        } else {
            let p = if matches!(c.id, 42341 | 43173) { B } else { A };
            let mut d = body(colors);
            if c.id == 42341 {
                d = CardDefinitionBuilder::new(CardId::new(), "Bicolored instant")
                    .card_types(vec![Instant])
                    .color_indicator(colors)
                    .build();
            }
            if matches!(c.id, 51862 | 2187 | 60764) {
                d.card.color_indicator = None;
                d.card.mana_cost = Some(ManaCost::from_pips(if c.id == 60764 {
                    if reverse {
                        vec![vec![ManaSymbol::Blue]]
                    } else {
                        vec![vec![ManaSymbol::Black, ManaSymbol::Blue]]
                    }
                } else {
                    vec![
                        vec![ManaSymbol::Blue],
                        vec![ManaSymbol::Black],
                        vec![ManaSymbol::Blue],
                    ]
                }));
            }
            let s = g.create_object_from_definition(&d, p, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, p));
            assert_eq!(
                g.current_colors(s),
                Some(if c.id == 60764 && reverse { U } else { colors })
            );
            q.entries.extend(ironsmith::check_triggers(
                &g,
                &TriggerEvent::new_with_provenance(
                    SpellCastEvent::from_completed_cast(s, p, Zone::Hand, &g),
                    Default::default(),
                ),
            ));
        }
        q.entries.retain(|tr| tr.source == src);
        let n = match c.id {
            16954 => 0,
            60764 => usize::from(reverse),
            _ if c.scenario == "both" => 2,
            _ => 1,
        };
        assert_eq!(q.entries.len(), n);
        let base = g.stack.len();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        assert_eq!(g.stack.len(), base + n);
        if n == 2 {
            assert_eq!(dm.ordered, 2);
            let pair = [
                g.stack[base].trigger_identity,
                g.stack[base + 1].trigger_identity,
            ];
            assert_ne!(pair[0], pair[1]);
            if let Some(prior) = order {
                assert_eq!(prior, [pair[1], pair[0]])
            }
            order = Some(pair);
            if c.id == 11490 {
                assert_eq!(g.stack[base].targets == g.stack[base + 1].targets, !reverse);
            }
            if c.id == 15911 {
                done(&mut g);
                done(&mut g);
                assert!(!g.battlefield.contains(&witness) || g.is_tapped(witness));
                destroyed += usize::from(!g.battlefield.contains(&witness));
            }
        }
        if matches!(c.id, 51862 | 2187 | 27810 | 51274 | 42341 | 43173) {
            done(&mut g);
            match c.id {
                27810 => assert_eq!(g.player(A).unwrap().life, 21),
                2187 => assert_eq!(g.player(A).unwrap().life, 22),
                42341 => assert_eq!(g.player(B).unwrap().life, 18),
                _ => assert_eq!(
                    g.counter_count(src, CounterType::PlusOnePlusOne),
                    if c.id == 51862 { 2 } else { 1 }
                ),
            }
        }
    }
    if c.id == 15911 {
        assert_eq!(destroyed, 1);
    }
}
fn discount(c: &Case) {
    use ManaSymbol::*;
    let (a, b) = match c.id {
        27562 => (Red, Green),
        28264 => (Blue, White),
        45305 => (Blue, Red),
        63110 => (White, Black),
        64160 => (Green, Blue),
        67918 => (Red, White),
        _ => (Black, Green),
    };
    let mut g = game();
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    refresh(&mut g);
    for (symbols, n) in [
        (vec![Generic(3)], 0),
        (vec![Generic(3), a], 1),
        (vec![Generic(3), b], 1),
        (vec![Generic(3), a, b], if c.id == 28264 { 2 } else { 1 }),
    ] {
        let d = CardDefinitionBuilder::new(CardId::new(), "Test spell")
            .card_types(vec![Instant])
            .mana_cost(ManaCost::from_symbols(symbols))
            .build();
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        let o = g.object(id).unwrap();
        let cost = o.mana_cost.as_ref().unwrap();
        assert_eq!(
            calculate_effective_mana_cost(&g, A, o, cost).mana_value() + n,
            cost.mana_value()
        );
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "global" => globals(c),
        "radiance" => radiance(c),
        "sweep" => sweep(c),
        "predicate" => predicate(c),
        "single" | "both" => trigger(c),
        "discount" => discount(c),
        "overwrite" => {
            let mut g = game();
            let x = unit(&mut g, B, G.union(K));
            let expected = match c.id {
                2666 => K,
                10547 => U,
                14069 => R,
                45602 => W,
                _ => G,
            };
            g.create_object_from_definition(&body(N), A, Zone::Library);
            spell(&mut g, c, Some(Target::Object(x)));
            done(&mut g);
            assert_eq!(g.current_colors(x), Some(expected));
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        "all" => {
            let mut g = game();
            if c.id == 61501 {
                let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                for cs in [N, U, K, G.union(W)] {
                    let s = unit(&mut g, B, cs);
                    assert_eq!(legal(&g, x, s), cs == N || cs == G.union(W));
                }
            } else {
                for z in [
                    Zone::Library,
                    Zone::Hand,
                    Zone::Graveyard,
                    Zone::Exile,
                    Zone::Command,
                    Zone::Battlefield,
                    Zone::Stack,
                    Zone::OutsideGame,
                ] {
                    let x = g.create_object_from_definition(&c.def, A, z);
                    if z == Zone::Stack {
                        g.push_to_stack(StackEntry::new(x, A));
                    }
                    assert_eq!(
                        g.current_colors(x),
                        Some(Color::ALL.into_iter().collect()),
                        "{z:?}"
                    );
                }
            }
        }
        _ => panic!("unknown scenario"),
    }
}
