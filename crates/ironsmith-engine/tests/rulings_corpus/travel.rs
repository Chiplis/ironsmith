//! Play and put actions, including triggers acquired while in exile.
use super::*;
use ironsmith::{
    AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, LegalAction, StackEntry, Step, Subtype, Supertype, Target,
    TriggerEvent, TriggerQueue, Until, check_triggers,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, OrderContext, TargetsContext},
    effects::MoveToZoneEffect,
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    special_actions::{SpecialAction, perform},
};
const BF: Zone = Zone::Battlefield;
fn named(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
    g.turn.priority_player = Some(A);
}
fn can(g: &GameState, id: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .contains(&LegalAction::PlayLand { land_id: id })
}
fn start(g: &mut GameState, d: &CardDefinition, t: Vec<Target>, x: u32) {
    let s = place(g, d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(t).with_x(x));
}
fn stage(g: &mut GameState, id: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let (i, p) = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    g.push_to_stack(
        StackEntry::ability(id, A, p)
            .with_ability_index(i)
            .with_targets(targets),
    );
}
fn site(name: &str, types: &[Subtype]) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![Land])
        .subtypes(types.to_vec())
        .build()
}
fn fixture(types: &[CardType]) -> CardDefinition {
    let mut builder =
        CardDefinitionBuilder::new(CardId::new(), "Visitor").card_types(types.to_vec());
    if types.contains(&CardType::Creature) {
        builder = builder
            .subtypes(vec![Subtype::Plant])
            .power_toughness(PowerToughness::fixed(2, 2));
    }
    builder.build()
}

fn land(g: &mut GameState, owner: PlayerId) -> ObjectId {
    g.create_object_from_definition(&fixture(&[CardType::Land]), owner, Zone::Hand)
}

fn play(g: &mut GameState, id: ObjectId) -> ObjectId {
    let stable = g.object(id).unwrap().stable_id;
    perform(SpecialAction::PlayLand { card_id: id }, g, A, &mut First).unwrap();
    let new = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(new).unwrap().zone, Zone::Battlefield);
    new
}

fn put(g: &mut GameState, id: ObjectId, tapped: bool, dm: &mut dyn DecisionMaker) -> ObjectId {
    let obj = g.object(id).unwrap();
    let stable = obj.stable_id;
    let owner = obj.owner;
    let mut movement =
        MoveToZoneEffect::new(ChooseSpec::SpecificObject(id), Zone::Battlefield, false);
    movement.enters_tapped = tapped;
    let source =
        g.create_object_from_definition(&fixture(&[CardType::Artifact]), owner, Zone::Battlefield);
    g.stack.push(StackEntry::ability(
        source,
        owner,
        vec![Effect::new(movement)],
    ));
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    let new = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(new).unwrap().zone, Zone::Battlefield);
    assert_eq!(g.controller_of(g.object(new).unwrap()), owner);
    new
}

fn count(g: &mut GameState, source: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries
        .iter()
        .filter(|t| t.source == source && t.controller == A)
        .count()
}

struct Top(ObjectId, bool);
impl DecisionMaker for Top {
    fn decide_order(&mut self, _: &GameState, ctx: &OrderContext) -> Vec<ObjectId> {
        assert_eq!(ctx.player, A);
        assert_eq!(ctx.items.len(), 2);
        self.1 = true;
        let first = ctx
            .item_sources
            .iter()
            .position(|s| *s == Some(self.0))
            .unwrap();
        vec![ctx.items[first].0, ctx.items[1 - first].0]
    }
    fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        ctx.requirements
            .iter()
            .flat_map(|r| r.legal_targets.iter().take(r.min_targets).cloned())
            .collect()
    }
}

fn order(g: &mut GameState, source: ObjectId) {
    // Supply each kind of target needed by the landfall subjects.
    let plant = fixture(&[CardType::Creature]);
    g.create_object_from_definition(&plant, A, Zone::Battlefield);
    g.create_object_from_definition(&plant, B, Zone::Battlefield);
    g.create_object_from_definition(&plant, A, Zone::Graveyard);
    let observer = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(
            ironsmith::triggers::Trigger::enters_battlefield(
                ironsmith::ObjectFilter::land().controlled_by(ironsmith::PlayerFilter::You),
                None,
            ),
            vec![Effect::gain_life(1)],
        )
        .build();
    let witness = g.create_object_from_definition(&observer, A, Zone::Battlefield);
    let id = land(g, A);
    play(g, id);
    for (top, bottom) in [(source, witness), (witness, source)] {
        let mut state = g.clone();
        let mut dm = Top(top, false);
        put_triggers_on_stack_with_dm(&mut state, &mut TriggerQueue::new(), &mut dm).unwrap();
        assert!(dm.1, "controller must have a choice of order");
        assert_eq!(
            state.stack.iter().map(|e| e.object_id).collect::<Vec<_>>(),
            vec![bottom, top]
        );
        if top == witness {
            resolve_stack_entry_with(&mut state, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(state.player(A).unwrap().life, 21);
            assert_eq!(state.stack.len(), 1);
            assert_eq!(state.stack.last().unwrap().object_id, source);
        }
    }
}

struct Pay(bool);
impl DecisionMaker for Pay {
    fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
        self.0 && ctx.can_accept
    }
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn step(g: &mut GameState, s: Step) -> TriggerQueue {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn cosima(c: &Case) {
    let mut g = game();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    let src = place(&mut g, &c.def, A, BF);
    let key = g.object(src).unwrap().stable_id;
    if c.id == 13458 {
        let mut absent = g.clone();
        absent.move_object_by_effect(src, Zone::Graveyard).unwrap();
        assert!(step(&mut absent, Step::Upkeep).entries.is_empty());
    }
    let q = step(&mut g, Step::Upkeep);
    assert_eq!(q.entries.len(), 1);
    stack(&mut g, q);
    if c.id == 13458 {
        let mut gone = g.clone();
        gone.move_object_by_effect(src, Zone::Graveyard).unwrap();
        solve(&mut gone);
        assert!(gone.exile.is_empty());
        assert_eq!(gone.player(A).unwrap().graveyard.len(), 1);
    }
    solve(&mut g);
    let ex = g.find_object_by_stable_id(key).unwrap();
    assert!(g.exile.contains(&ex));
    if c.id == 13458 {
        return;
    }
    for _ in 0..4 {
        place(&mut g, &site("Draw", &[]), A, Zone::Library);
    }
    let n = if c.id == 13471 { 0 } else { 2 };
    for i in 0..=n {
        let l = land(&mut g, A);
        put(&mut g, l, false, &mut First);
        // Only Cosima can trigger here, even if the engine anchors it to the original source ID.
        let q = pending(&mut g);
        assert_eq!(q.entries.len(), 1, "exile trigger");
        stack(&mut g, q);
        if i < n {
            solve(&mut g);
            assert!(g.exile.contains(&ex));
            assert_eq!(g.counter_count(ex, CounterType::Voyage), i + 1);
        } else {
            if c.id == 13459 {
                for back in [false, true] {
                    let mut h = g.clone();
                    let away = h.move_object_by_effect(ex, Zone::Hand).unwrap();
                    let now = if back {
                        h.move_object_by_effect(away, Zone::Exile).unwrap()
                    } else {
                        away
                    };
                    resolve_stack_entry_with(&mut h, &mut Pay(false))
                        .unwrap()
                        .expect_complete();
                    assert_eq!(h.find_object_by_stable_id(key), Some(now));
                    assert_eq!(h.player(A).unwrap().library.len(), 4);
                }
            }
            resolve_stack_entry_with(&mut g, &mut Pay(false))
                .unwrap()
                .expect_complete();
            let now = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&now));
            assert!(g.stack.is_empty());
            assert_eq!(g.counter_count(now, CounterType::PlusOnePlusOne), n);
            assert_eq!(g.player(A).unwrap().hand.len(), n as usize);
        }
    }
}
fn timing(g: &GameState, id: ObjectId) {
    assert!(can(g, id), "main-phase permission");
    let mut h = g.clone();
    h.turn.phase = Phase::Ending;
    h.turn.step = Some(Step::End);
    assert!(!can(&h, id));
    let mut h = g.clone();
    let s = h.new_object_id();
    h.push_to_stack(StackEntry::ability(s, A, vec![Effect::gain_life(1)]));
    assert!(!can(&h, id));
}
fn keel(c: &Case) {
    let mut g = game();
    let src = place(&mut g, c.faces.last().unwrap(), A, BF);
    let vehicle = CardDefinitionBuilder::new(CardId::new(), "Pilot's craft")
        .card_types(vec![Artifact, Creature])
        .subtypes(vec![Subtype::Vehicle])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let v = place(&mut g, &vehicle, A, BF);
    for _ in 0..2 {
        place(&mut g, &site("Stolen", &[]), B, Zone::Library);
    }
    let hit = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            v,
            DamageTarget::Player(B),
            2,
            true,
            EventCause::combat_damage(v),
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    for e in check_triggers(&g, &hit) {
        if e.source == src {
            q.add(e);
        }
    }
    assert_eq!(q.entries.len(), 1);
    stack(&mut g, q);
    solve(&mut g);
    assert_eq!(g.exile.len(), 2);
    let a = g.exile[0];
    let b = g.exile[1];
    if c.id == 13470 {
        let mut h = g.clone();
        let s = h.new_object_id();
        ironsmith::execute_effect(
            &mut h,
            &Effect::gain_control_with_duration(ChooseSpec::SpecificObject(src), Until::EndOfTurn),
            &mut ironsmith::EffectContext::new_default(s, B),
        )
        .unwrap();
        h.refresh_continuous_state().unwrap();
        assert_eq!(h.current_controller(src), Some(B));
        assert!(can(&h, a));
        g.move_object_by_effect(src, Zone::Graveyard).unwrap();
    }
    timing(&g, a);
    let x = play(&mut g, a);
    assert_eq!(g.current_controller(x), Some(A));
    assert!(!can(&g, b));
}
fn entry(c: &Case) {
    for played in [false, true] {
        let mut g = game();
        let opp = matches!(c.id, 9028 | 17252);
        let src = place(
            &mut g,
            &c.def,
            if opp || c.id == 70080 { B } else { A },
            if c.id == 31486 { Zone::Graveyard } else { BF },
        );
        let watch = if c.id == 2192 {
            place(&mut g, &named("Horn of Greed"), A, BF)
        } else {
            src
        };
        let d = CardDefinitionBuilder::new(CardId::new(), "Test land")
            .card_types(vec![Land])
            .supertypes(vec![Supertype::Legendary])
            .build();
        let x = place(&mut g, &d, A, Zone::Hand);
        if played {
            play(&mut g, x);
        } else {
            put(&mut g, x, false, &mut First);
        }
        let q = pending(&mut g);
        let hits = q.entries.iter().filter(|e| e.source == watch).count();
        match c.id {
            41676 => assert_eq!(step(&mut g, Step::End).entries.len(), usize::from(!played)),
            70080 => {
                assert_eq!(hits, 0);
                let y = land(&mut g, A);
                put(&mut g, y, false, &mut First);
                assert_eq!(
                    pending(&mut g)
                        .entries
                        .iter()
                        .filter(|e| e.source == src)
                        .count(),
                    1
                );
            }
            2511 | 31486 | 61987 => assert_eq!(hits, 1),
            _ => assert_eq!(hits, usize::from(played)),
        }
    }
}
fn nog(g: &mut GameState, c: &Case) {
    let src = place(g, &c.def, A, BF);
    for i in 0..2 {
        stage(g, src, false, i, vec![]);
        solve(g);
    }
}
fn extra(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "Explorer", 2, 2);
    let top = c.id == 47027;
    let repeats = if matches!(c.id, 5734 | 6112 | 20942 | 36483 | 44380 | 47026 | 56483) {
        2
    } else {
        1
    };
    if c.id == 44378 {
        place(&mut g, &site("Paid", &[]), A, BF);
    }
    for _ in 0..12 {
        place(&mut g, &site("Bonus", &[]), A, Zone::Library);
    }
    for _ in 0..repeats {
        match c.id {
            47026 | 47027 => {
                place(&mut g, &c.def, A, BF);
            }
            45695 => {
                nog(&mut g, c);
                place(&mut g, &named("Exploration"), A, BF);
            }
            _ => {
                let d = if matches!(c.id, 5734 | 6112 | 36483) {
                    c.faces.last().unwrap()
                } else {
                    &c.def
                };
                let t = if matches!(c.id, 20933 | 20942) {
                    vec![Target::Object(x)]
                } else {
                    vec![]
                };
                start(&mut g, d, t, if c.id == 44378 { 3 } else { 1 });
                solve(&mut g);
            }
        }
    }
    if matches!(c.id, 56484 | 44378) {
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        assert!(
            !g.battlefield
                .iter()
                .any(|&x| g.current_has_card_type(x, Land))
        );
    }
    let total = match c.id {
        44378 | 63713 => 4,
        45695 => 3,
        _ => repeats + 1,
    };
    for i in 0..=total {
        let x = if top {
            *g.player(A).unwrap().library.last().unwrap()
        } else if c.id == 56484 && i == 0 {
            g.player(A).unwrap().hand[0]
        } else {
            land(&mut g, A)
        };
        if i == 0 {
            timing(&g, x);
        }
        assert_eq!(can(&g, x), i < total, "land play {}", i + 1);
        if i < total {
            play(&mut g, x);
        }
    }
}
fn permission(c: &Case) {
    let mut g = game();
    match c.id {
        3432 | 3790 => {
            let card = if c.id == 3432 {
                place(&mut g, &c.def, A, Zone::Hand)
            } else {
                place(&mut g, &c.def, A, BF);
                place(&mut g, &named("Grizzly Bears"), A, Zone::Hand)
            };
            let l = land(&mut g, A);
            assert!(can(&g, l));
            assert!(!can(&g, card));
            if c.id == 3790 {
                let id = put(&mut g, card, false, &mut First);
                assert!(g.current_has_card_type(id, Land));
            }
        }
        1166 | 39048 | 60610 | 60611 | 70104 => {
            let x = land(&mut g, A);
            assert!(can(&g, x));
            if matches!(c.id, 1166 | 39048) {
                place(&mut g, &c.def, A, BF);
                if c.id == 39048 {
                    for _ in 0..10 {
                        place(&mut g, &site("Count", &[]), A, BF);
                    }
                }
            } else {
                place(&mut g, &named("Exploration"), A, BF);
                place(&mut g, &site("Draw", &[]), A, Zone::Library);
                start(&mut g, &c.def, vec![Target::Player(A)], 0);
                solve(&mut g);
            }
            assert!(!can(&g, x));
            put(&mut g, x, false, &mut First);
            let y = land(&mut g, A);
            assert!(!can(&g, y));
            assert_eq!(g.player(A).unwrap().lands_played_this_turn, 0);
        }
        13595 => {
            let id = place(&mut g, &site("Top", &[]), A, Zone::Library);
            assert!(!can(&g, id));
            place(&mut g, &c.def, A, BF);
            timing(&g, id);
            play(&mut g, id);
        }
        _ => {
            let id = place(&mut g, &site("Past", &[]), A, Zone::Graveyard);
            assert!(!can(&g, id));
            if c.id == 45694 {
                nog(&mut g, c);
            } else {
                place(&mut g, &named("Crucible of Worlds"), A, BF);
                assert!(can(&g, id));
                place(&mut g, &c.def, if c.id == 69026 { B } else { A }, BF);
            }
            if c.id == 69026 {
                assert!(!can(&g, id));
                return;
            }
            timing(&g, id);
            play(&mut g, id);
            if c.id == 54355 {
                let q = pending(&mut g);
                assert_eq!(q.entries.len(), 1);
                place(&mut g, &site("Draw", &[]), A, Zone::Library);
                stack(&mut g, q);
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            if c.id == 74724 {
                let l = place(&mut g, &site("Other", &[]), A, Zone::Library);
                put(&mut g, l, false, &mut First);
            }
        }
    }
}
fn via_effect(c: &Case) {
    for other in [false, true] {
        let mut g = game();
        if other {
            g.player_mut(A).unwrap().lands_played_this_turn = 1;
            if !matches!(c.id, 25599 | 51388 | 51912 | 29976 | 40638) {
                g.turn.active_player = B;
            }
        }
        let observer = place(&mut g, &named("Horn of Greed"), A, BF);
        let landdef = if c.id == 41386 {
            site("Gate", &[Subtype::Gate])
        } else {
            super::limited::basic()
        };
        let z = match c.id {
            4585 | 29976 | 41386 | 51388 | 51912 => Zone::Library,
            56502 if other => Zone::Graveyard,
            _ => Zone::Hand,
        };
        let l = place(&mut g, &landdef, A, z);
        let key = g.object(l).unwrap().stable_id;
        if c.id == 29976 {
            place(&mut g, &landdef, A, z);
        }
        if c.id == 21655 {
            for _ in 0..2 {
                place(&mut g, &fixture(&[Artifact]), A, Zone::Library);
            }
        }
        if matches!(c.id, 21655 | 29976 | 51912 | 64599) {
            let ts = if c.id == 64599 {
                vec![Target::Object(creature(&mut g, "Grow", 1, 1))]
            } else {
                vec![]
            };
            start(&mut g, &c.def, ts, 0);
        } else {
            let id = place(&mut g, &c.def, A, BF);
            let ts = if c.id == 56502 && other {
                vec![Target::Object(l)]
            } else {
                vec![]
            };
            stage(
                &mut g,
                id,
                matches!(c.id, 4585 | 21189 | 40638 | 51388 | 56502),
                usize::from(matches!(c.id, 41386 | 66114)),
                ts,
            );
            if c.id == 56502 {
                g.stack.last_mut().unwrap().chosen_modes = Some(vec![usize::from(other)]);
            }
        }
        solve(&mut g);
        let new = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&new));
        if c.id == 29976 {
            assert!(g.player(A).unwrap().library.is_empty());
        }
        assert_eq!(
            g.player(A).unwrap().lands_played_this_turn,
            u32::from(other)
        );
        assert_eq!(count(&mut g, observer), 0);
        if !other {
            let y = land(&mut g, A);
            assert!(can(&g, y));
        }
    }
}
fn sites(g: &mut GameState, who: PlayerId, n: usize) {
    for _ in 0..n {
        place(g, &site("Site", &[]), who, BF);
    }
}
fn lands(c: &Case) {
    for more in [false, true] {
        let mut g = if c.id == 34535 {
            GameState::new(vec!["A".into(), "B".into(), "C".into()], 20)
        } else {
            game()
        };
        g.turn.active_player = A;
        g.turn.priority_player = Some(A);
        g.turn.phase = Phase::FirstMain;
        g.turn.step = None;
        if matches!(c.id, 14328 | 34535) {
            let src = place(&mut g, &c.def, A, BF);
            sites(&mut g, A, 3 + usize::from(more));
            if c.id == 34535 {
                sites(&mut g, B, 1);
                sites(&mut g, PlayerId(2), 5 + 2 * usize::from(more));
            }
            super::myriad::fund(&mut g, "2");
            let offered=ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index:1,..} if *source==src));
            assert_eq!(offered, more);
            continue;
        }
        let n = if c.id == 76838 { 7 } else { 4 };
        sites(&mut g, A, n);
        for _ in 0..2 {
            place(&mut g, &super::limited::basic(), A, Zone::Library);
        }
        let x = creature(&mut g, "Target", 1, 10);
        if c.id == 76838 {
            let src = place(&mut g, &c.def, A, BF);
            stage(&mut g, src, false, 1, vec![]);
        } else {
            start(
                &mut g,
                &c.def,
                if c.id == 62919 {
                    vec![Target::Object(x)]
                } else {
                    vec![]
                },
                0,
            );
        }
        if more {
            sites(&mut g, A, 1);
        }
        solve(&mut g);
        let total = (n + usize::from(more)) as u32;
        match c.id {
            76838 => assert_eq!(g.player(A).unwrap().hand.len(), 1 + usize::from(more)),
            19509 => assert_eq!(g.player(A).unwrap().library.len(), 1 + usize::from(more)),
            62919 => assert_eq!(g.damage_on(x) as u32, total),
            27309 => assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.counter_count(x, CounterType::PlusOnePlusOne) == total)
                    .count(),
                2
            ),
            _ => unreachable!(),
        }
    }
}
fn types(c: &Case) {
    let mut g = game();
    match c.id {
        1644 => {
            let site = place(&mut g, &named("Badlands"), A, BF);
            let green = place(&mut g, &named("Grizzly Bears"), A, BF);
            start(&mut g, &c.def, vec![], 0);
            solve(&mut g);
            assert!(g.battlefield.contains(&site));
            assert!(!g.battlefield.contains(&green));
        }
        4851 => {
            for z in [Zone::Hand, Zone::Graveyard, Zone::Library, Zone::Exile, BF] {
                let id = place(&mut g, &c.def, A, z);
                for s in [Subtype::Mountain, Subtype::Swamp] {
                    assert!(g.current_has_subtype(id, s));
                }
                assert!(!g.current_has_subtype(id, Subtype::Forest));
            }
        }
        11359 | 35402 | 67679 => {
            sites(&mut g, A, 4);
            let x = place(&mut g, &named("Badlands"), A, BF);
            let y = place(&mut g, &site("Test", &[Subtype::Island]), A, BF);
            let z = place(&mut g, &site("Control", &[Subtype::Forest]), B, BF);
            let state = |g: &GameState, id: ObjectId| {
                (
                    g.current_subtypes(id).unwrap(),
                    g.current_abilities(id).unwrap().len(),
                )
            };
            let prior = [x, y, z].map(|id| state(&g, id));
            place(&mut g, &c.def, A, BF);
            g.refresh_continuous_state().unwrap();
            for (i, id) in [x, y, z].into_iter().enumerate() {
                let (types, n) = state(&g, id);
                assert_eq!(types, prior[i].0);
                assert_eq!(n, prior[i].1 + usize::from(id != z));
            }
        }
        _ => {
            let dual = place(&mut g, &named("Badlands"), B, BF);
            let d = CardDefinitionBuilder::new(CardId::new(), "Protected")
                .card_types(vec![Land])
                .subtypes(vec![Subtype::Forest])
                .shroud()
                .build();
            let ours = place(&mut g, &d, A, BF);
            let stay = place(&mut g, &site("Safe", &[]), A, BF);
            let src = place(&mut g, &c.def, A, BF);
            stage(&mut g, src, true, 0, vec![]);
            assert!(g.stack[0].targets.is_empty());
            solve(&mut g);
            assert!(g.battlefield.contains(&stay));
            assert!(!g.battlefield.contains(&ours));
            assert!(!g.battlefield.contains(&dual));
        }
    }
}
fn tap(c: &Case) {
    for effect in [false, true] {
        let mut g = game();
        if effect {
            if c.id == 44379 {
                start(&mut g, &c.def, vec![], 0);
                solve(&mut g);
            } else {
                place(&mut g, &c.def, B, BF);
            }
        }
        let id = place(&mut g, &named("Seachrome Coast"), A, Zone::Hand);
        let x = play(&mut g, id);
        assert_eq!(g.is_tapped(x), effect);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "cosima" => cosima(c),
        "keel" => keel(c),
        "entry" => entry(c),
        "order" => {
            let mut g = game();
            let src = place(&mut g, &c.def, A, Zone::Graveyard);
            order(&mut g, src);
        }
        "permission" => permission(c),
        "extra" => extra(c),
        "put" => via_effect(c),
        "lands" => lands(c),
        "types" => types(c),
        "tap" => tap(c),
        _ => unreachable!(),
    }
}
