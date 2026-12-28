//! Stage the subject's spell or printed ability. Prior choices must not
//! have moved cards, granted control, or added counters at the next prompt.
use super::*;
use ironsmith::{
    AbilityKind, ColorSet, DecisionMaker, StackEntry, Subtype, Supertype, Target,
    color::Color,
    decisions::context::{
        BooleanContext, ColorsContext, SelectObjectsContext, TextInputContext, ViewCardsContext,
    },
    game_loop::resolve_stack_entry_with,
};
const C: PlayerId = PlayerId(2);
const ALL: [PlayerId; 3] = [A, B, C];
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn setup(active: PlayerId) -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = active;
    g.turn.priority_player = Some(active);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn body(name: &str) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 3))
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn stage(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let d = if matches!(c.id, 51620 | 51624 | 51625) {
        c.faces.last().unwrap()
    } else {
        &c.def
    };
    let mut e = if matches!(
        c.id,
        1179 | 4260
            | 13185
            | 18745
            | 22235
            | 22236
            | 24745
            | 24749
            | 31273
            | 34638
            | 37776
            | 37777
            | 47286
            | 47288
            | 51770
            | 52003
            | 55103
            | 63947
            | 65922
            | 68711
            | 74449
            | 74450
    ) {
        let src = put(g, d, A, Zone::Battlefield);
        let (i, program) = g
            .current_abilities(src)
            .unwrap()
            .into_iter()
            .enumerate()
            .filter_map(|(i, a)| match a.kind {
                AbilityKind::Activated(t) if matches!(c.id, 51770 | 74449 | 74450) => {
                    Some((i, t.effects))
                }
                AbilityKind::Triggered(t) if !matches!(c.id, 51770 | 74449 | 74450) => {
                    Some((i, t.effects))
                }
                _ => None,
            })
            .nth(usize::from(c.id == 51770))
            .expect("ability");
        let o = g.object(src).unwrap();
        let entry = StackEntry::ability(src, A, program)
            .with_ability_index(i)
            .with_source_info(o.stable_id, o.name.to_string());
        if matches!(c.id, 24745 | 55103 | 74449 | 74450) {
            g.move_object_by_effect(
                src,
                if c.id == 55103 {
                    Zone::Graveyard
                } else {
                    Zone::Exile
                },
            )
            .unwrap();
        }
        entry
    } else {
        StackEntry::new(put(g, d, A, Zone::Stack), A)
    };
    if matches!(c.id, 52000 | 52003) {
        e = e.with_chosen_modes(Some(vec![0]));
    }
    g.push_to_stack(e.with_targets(targets));
}
#[derive(Default)]
struct Trace {
    picks: [Vec<ObjectId>; 3],
    order: Vec<PlayerId>,
    decisions: Vec<PlayerId>,
    watch: Vec<(ObjectId, Zone, PlayerId)>,
    freeze: bool,
    decline: Option<PlayerId>,
    forbid: Vec<ObjectId>,
    treasure: bool,
    prior: Vec<ObjectId>,
    distinct: bool,
    hidden: bool,
    drawn_land: bool,
    naming: bool,
}
impl Trace {
    fn check(&self, g: &GameState) {
        if !self.freeze {
            return;
        }
        for &(id, z, p) in &self.watch {
            let o = g.object(id).expect("card moved before all players chose");
            assert_eq!(o.zone, z);
            if z == Zone::Battlefield {
                assert_eq!(g.current_controller(id), Some(p));
                assert_eq!(g.counter_count(id, PLUS), 0);
                assert_eq!(g.counter_count(id, CounterType::Doom), 0);
            }
        }
        if self.treasure {
            assert!(
                !g.battlefield
                    .iter()
                    .any(|&id| g.current_has_subtype(id, Subtype::Treasure))
            )
        }
    }
    fn want(&mut self, p: PlayerId, id: ObjectId) {
        self.picks[p.0 as usize].push(id)
    }
}
impl DecisionMaker for Trace {
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.check(g);
        self.order.push(c.player);
        assert!(self.order.len() < 12);
        let legal: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        assert!(!self.forbid.iter().any(|id| legal.contains(id)));
        if self.distinct {
            assert!(!self.prior.iter().any(|x| legal.contains(x)));
        }
        let v = if self.drawn_land && c.player == A {
            vec![
                *legal
                    .iter()
                    .find(|&&id| g.object(id).unwrap().name == "Seat 0 choice 0")
                    .expect("just-drawn land is selectable"),
            ]
        } else {
            self.picks[c.player.0 as usize].clone()
        };
        assert!(
            v.iter().all(|x| legal.contains(x)),
            "{:?}: wanted {:?} in {:?}",
            c.player,
            v,
            legal
        );
        assert!(v.len() >= c.min && c.max.is_none_or(|n| v.len() <= n));
        self.prior.extend_from_slice(&v);
        v
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        self.check(g);
        self.decisions.push(c.player);
        assert!(self.decisions.len() < 12);
        Some(c.player) != self.decline
    }
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        // ChoosePlayerOptionEffect prompts through the generic option menu.
        let color = match c.player {
            A => "blue",
            B => "green",
            _ => "red",
        };
        if c.options.len() == 5
            && let Some(choice) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.eq_ignore_ascii_case(color))
        {
            self.check(g);
            self.order.push(c.player);
            return vec![choice.index];
        }
        ironsmith::decision::SelectFirstDecisionMaker.decide_options(g, c)
    }
    fn decide_colors(&mut self, g: &GameState, c: &ColorsContext) -> Vec<Color> {
        self.check(g);
        self.order.push(c.player);
        vec![match c.player {
            A => Color::Blue,
            B => Color::Green,
            _ => Color::Red,
        }]
    }
    fn decide_text(&mut self, g: &GameState, c: &TextInputContext) -> String {
        self.check(g);
        self.order.push(c.player);
        if c.player == B {
            "Island".into()
        } else {
            "Forest".into()
        }
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        _: PlayerId,
        cards: &[ObjectId],
        ctx: &ViewCardsContext,
    ) {
        if !cards.is_empty() && ctx.public {
            assert!(!self.hidden, "chosen hand cards revealed");
            if self.naming {
                assert!(self.order.len() >= 3, "revealed before names were chosen")
            }
        }
    }
}
fn run_trace(g: &mut GameState, dm: &mut Trace) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn table(c: &Case) {
    let active = if matches!(c.id, 1179 | 47286 | 47288) {
        A
    } else {
        C
    };
    let mut g = setup(active);
    let mut dm = Trace {
        freeze: matches!(
            c.id,
            1179 | 47288 | 17580 | 13054 | 18745 | 22236 | 24749 | 24907 | 46667 | 51620 | 63947
        ),
        distinct: c.id == 24907,
        ..Default::default()
    };
    let mut rows = vec![];
    for p in ALL {
        let mut row = vec![];
        for i in 0..3 {
            let mut d = body(&format!("Seat {} card {i}", p.0)).shroud();
            if c.id == 18745 {
                d = d.card_types(vec![CardType::Artifact, CardType::Creature]);
            }
            if matches!(c.id, 46667 | 46668) && i == 2 {
                d = d.power_toughness(PowerToughness::fixed(1, 1));
            }
            let x = put(&mut g, &d.build(), p, Zone::Battlefield);
            dm.watch.push((x, Zone::Battlefield, p));
            row.push(x);
        }
        rows.push(row);
    }
    for p in ALL {
        let i = p.0 as usize;
        match c.id {
            18745 => dm.want(p, rows[1][0]),
            24907 | 24908 => {
                let l = put(
                    &mut g,
                    &CardDefinitionBuilder::new(CardId::new(), "Artifact Land")
                        .card_types(vec![CardType::Artifact, CardType::Land])
                        .build(),
                    p,
                    Zone::Battlefield,
                );
                dm.forbid.push(l);
                dm.want(p, rows[(i + 1) % 3][0]);
            }
            24745 | 24749 => {
                dm.want(p, rows[i][0]);
                dm.want(p, rows[i][1]);
            }
            46667 | 46668 | 51620 | 51624 | 51625 | 63947 if p == A => (),
            _ => dm.want(p, rows[i][0]),
        }
    }
    stage(&mut g, c, vec![]);
    run_trace(&mut g, &mut dm);
    if c.id == 51625 {
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(ironsmith::Step::Cleanup);
        ironsmith::turn::execute_cleanup_step(&mut g);
        g.refresh_continuous_state().unwrap();
    }
    for (i, r) in rows.iter().enumerate() {
        let on = |n: usize| g.battlefield.contains(&r[n]);
        match c.id {
            1179 | 47286 | 47288 => {
                assert_eq!(g.counter_count(r[0], PLUS), 2);
                assert_eq!(g.counter_count(r[1], PLUS), 0);
                if c.id == 1179 {
                    assert!(g.is_goaded(r[0]) && !g.is_goaded(r[1]));
                }
            }
            22235 | 22236 => {
                assert_eq!(g.counter_count(r[0], CounterType::Doom), 1);
                assert_eq!(g.counter_count(r[1], CounterType::Doom), 0);
            }
            24745 => assert!(on(0) && on(1) && on(2)),
            24749 => {
                assert!(!on(0) && !on(1) && on(2));
                assert_eq!(g.exile.len(), 6);
            }
            18745 => {
                assert_eq!(on(0), i != 1);
                assert!(on(1) && on(2));
            }
            51620 | 51624 | 51625 => {
                assert_eq!(g.current_controller(r[0]), Some(A));
                assert_eq!(g.current_controller(r[1]), Some(ALL[i]));
            }
            46667 | 46668 | 63947 => {
                assert_eq!(on(0), i == 0);
                assert!(on(1) && on(2));
                if c.id == 63947 {
                    assert_eq!(g.player(ALL[i]).unwrap().hand.len(), usize::from(i != 0));
                } else {
                    assert_eq!(g.exile.len(), 2);
                }
            }
            _ => {
                assert!(on(0) && !on(1) && !on(2));
                if c.id == 13054 {
                    assert_eq!(g.player(ALL[i]).unwrap().hand.len(), 2)
                } else {
                    assert_eq!(
                        g.player(ALL[i]).unwrap().graveyard.len(),
                        2 + usize::from(i == 0)
                    )
                }
            }
        }
    }
    assert!(dm.forbid.iter().all(|x| g.battlefield.contains(x)));
    if dm.freeze {
        assert_eq!(
            dm.order,
            match c.id {
                1179 | 47288 | 18745 => vec![A, B, C],
                24907 => vec![A, C, B],
                46667 | 51620 | 63947 => vec![C, B],
                _ => vec![C, A, B],
            }
        );
    }
}
fn zones(c: &Case) {
    let opponents = matches!(c.id, 18556 | 34638 | 74449 | 74450);
    let active = if matches!(c.id, 4260 | 37776 | 37777) {
        A
    } else {
        C
    };
    let mut g = setup(active);
    let z = if matches!(c.id, 4260 | 18556 | 74449 | 74450) {
        Zone::Graveyard
    } else {
        Zone::Hand
    };
    let mut dm = Trace {
        freeze: !matches!(c.id, 74449 | 37776 | 58738),
        drawn_land: matches!(c.id, 37776 | 37777),
        ..Default::default()
    };
    for p in ALL {
        let count = if c.id == 74449 {
            if p == B { 1 } else { 2 }
        } else {
            3
        };
        for i in 0..count {
            let name = format!("Seat {} choice {i}", p.0);
            let d = match c.id {
                34638 => body(&name).supertypes(vec![Supertype::Legendary]).build(),
                37776 | 37777 => CardDefinitionBuilder::new(CardId::new(), &name)
                    .card_types(vec![CardType::Land])
                    .build(),
                _ => body(&name).build(),
            };
            let zone = if matches!(c.id, 37776 | 37777) && i == 0 && p == A {
                Zone::Library
            } else {
                z
            };
            let id = put(&mut g, &d, p, zone);
            if zone == z {
                dm.watch.push((id, z, p));
            }
            if !(opponents && p == A) && i < if matches!(c.id, 74449 | 74450) { 2 } else { 1 } {
                dm.want(p, id)
            }
        }
    }
    stage(&mut g, c, vec![]);
    assert!(dm.order.is_empty());
    run_trace(&mut g, &mut dm);
    for p in ALL {
        let pl = g.player(p).unwrap();
        match c.id {
            74449 => {
                assert_eq!(pl.graveyard.len(), if p == B { 1 } else { 2 });
                assert_eq!(g.exile.len(), 1);
            }
            74450 => {
                assert_eq!(pl.graveyard.len(), if p == A { 3 } else { 2 });
                assert_eq!(g.exile.len(), 3);
                if p != A {
                    assert!(
                        dm.picks[p.0 as usize]
                            .iter()
                            .all(|x| pl.graveyard.contains(x))
                    );
                }
            }
            4260 => {
                assert_eq!(pl.graveyard.len(), 2);
                assert_eq!(g.exile.len(), 3);
            }
            _ => {
                if opponents && p == A {
                    continue;
                }
                let name = format!("Seat {} choice 0", p.0);
                let id = *g
                    .battlefield
                    .iter()
                    .find(|&&x| g.object(x).unwrap().name == name.as_str())
                    .expect("selected permanent entered");
                assert_eq!(
                    g.current_controller(id),
                    Some(if c.id == 18556 { A } else { p })
                );
                assert_eq!(
                    if z == Zone::Hand {
                        pl.hand.len()
                    } else {
                        pl.graveyard.len()
                    },
                    2
                );
            }
        }
    }
    if dm.freeze {
        assert_eq!(
            dm.order,
            if opponents {
                vec![C, B]
            } else if active == A {
                vec![A, B, C]
            } else {
                vec![C, A, B]
            }
        );
    }
}
fn wheel(c: &Case) {
    let contract = c.id == 65922;
    let mut g = setup(if contract { A } else { C });
    let mut dm = Trace {
        freeze: true,
        treasure: contract,
        decline: (!contract).then_some(B),
        ..Default::default()
    };
    if !contract {
        for p in ALL {
            for _ in 0..8 {
                put(&mut g, &body("Deck").build(), p, Zone::Library);
            }
            if c.id != 62686 || p != C {
                let id = put(&mut g, &body("Original").build(), p, Zone::Hand);
                dm.watch.push((id, Zone::Hand, p));
            }
        }
    }
    stage(&mut g, c, vec![]);
    run_trace(&mut g, &mut dm);
    if contract {
        assert_eq!(dm.decisions, vec![B, C]);
        for p in ALL {
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&id| g.current_controller(id) == Some(p)
                        && g.current_has_subtype(id, Subtype::Treasure))
                    .count(),
                if p == A { 2 } else { 1 }
            )
        }
    } else {
        assert_eq!(dm.decisions, vec![C, A, B]);
        for p in ALL {
            let pl = g.player(p).unwrap();
            assert_eq!(pl.hand.len(), if p == B { 1 } else { 7 });
            if p == B {
                assert_eq!(pl.library.len(), 8);
            }
        }
    }
}
fn colors(c: &Case) {
    let mut g = setup(C);
    let mut dm = Trace {
        freeze: true,
        ..Default::default()
    };
    let mut expected = vec![];
    for p in ALL {
        let x = put(
            &mut g,
            &CardDefinitionBuilder::new(CardId::new(), "Island")
                .card_types(vec![CardType::Land])
                .subtypes(vec![Subtype::Island])
                .build(),
            p,
            Zone::Battlefield,
        );
        expected.push((x, true));
        for (d, keep) in [
            (body("Blank"), true),
            (body("Blue").color_indicator(ColorSet::BLUE), p == A),
            (body("Green").color_indicator(ColorSet::GREEN), p == B),
            (
                body("Both").color_indicator(ColorSet::BLUE.union(ColorSet::GREEN)),
                false,
            ),
        ] {
            let x = put(&mut g, &d.build(), p, Zone::Battlefield);
            expected.push((x, keep));
            dm.watch.push((x, Zone::Battlefield, p));
        }
    }
    stage(&mut g, c, vec![]);
    run_trace(&mut g, &mut dm);
    if c.id == 57474 {
        assert_eq!(dm.order, vec![C, A, B]);
    }
    for (x, keep) in expected {
        assert_eq!(g.battlefield.contains(&x), keep, "permanent {x:?}");
    }
    assert_eq!(g.exile.len(), 7);
}
fn discard(c: &Case) {
    let mut g = setup(C);
    let mut dm = Trace {
        freeze: true,
        hidden: true,
        ..Default::default()
    };
    let n = if c.id == 52000 { 2 } else { 1 };
    for p in ALL {
        for i in 0..3 {
            let x = put(&mut g, &body(&format!("Keep {i}")).build(), p, Zone::Hand);
            dm.watch.push((x, Zone::Hand, p));
            if i < n {
                dm.want(p, x)
            }
            put(&mut g, &body("Draw").build(), p, Zone::Library);
        }
    }
    let targets = match c.id {
        68711 | 51770 => vec![Target::Player(B), Target::Player(A), Target::Player(C)],
        31273 => vec![Target::Player(B), Target::Player(C)],
        _ => vec![],
    };
    stage(&mut g, c, targets);
    run_trace(&mut g, &mut dm);
    let expected = if c.id == 31273 {
        vec![C, B]
    } else {
        vec![C, A, B]
    };
    assert_eq!(dm.order, expected);
    for p in expected {
        let pl = g.player(p).unwrap();
        assert_eq!(pl.hand.len(), 3 - n);
        assert!(dm.picks[p.0 as usize].iter().all(|x| !pl.hand.contains(x)));
        assert_eq!(pl.graveyard.len(), n + usize::from(p == A && c.id == 52000));
    }
}
fn names(c: &Case) {
    let mut g = setup(A);
    let mut dm = Trace {
        naming: true,
        freeze: true,
        ..Default::default()
    };
    for p in ALL {
        for name in ["Plains", if p == C { "Island" } else { "Forest" }] {
            let id = put(
                &mut g,
                &CardDefinitionBuilder::new(CardId::new(), name)
                    .card_types(vec![CardType::Land])
                    .build(),
                p,
                Zone::Library,
            );
            dm.watch.push((id, Zone::Library, p));
        }
    }
    stage(&mut g, c, vec![]);
    run_trace(&mut g, &mut dm);
    assert_eq!(dm.order, vec![A, B, C]);
    for p in ALL {
        let pl = g.player(p).unwrap();
        assert_eq!(pl.hand.len(), usize::from(p == A));
        assert_eq!(
            g.object(*pl.library.last().unwrap()).unwrap().name,
            "Plains"
        );
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "table" => table(c),
        "zones" => zones(c),
        "wheel" => wheel(c),
        "color" => colors(c),
        "discard" => discard(c),
        "name" => names(c),
        _ => unreachable!(),
    }
}
