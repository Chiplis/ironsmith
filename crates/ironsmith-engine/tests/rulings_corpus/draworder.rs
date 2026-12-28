//! Commit real draw instructions on the stack. Track each revealed object's
//! stable id across the zone change and distinguish puts from card draws.
use super::*;
use ironsmith::{
    AbilityKind, DecisionMaker, Effect, LegalAction, ManaCost, PlayerFilter, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, PartitionContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext, ViewCardsContext,
    },
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    ids::StableId,
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
const P: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Dm {
    yes: bool,
    preferred: Option<ObjectId>,
    chooser: Option<PlayerId>,
    asked: usize,
    seen: Vec<(PlayerId, StableId)>,
    dakra: bool,
    choices: Vec<String>,
}
impl DecisionMaker for Dm {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        if self.dakra {
            assert!(
                self.seen
                    .iter()
                    .map(|v| v.1)
                    .collect::<std::collections::HashSet<_>>()
                    .len()
                    == 2,
                "decision must follow both reveals"
            );
        }
        self.yes && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.description.to_lowercase().contains("replacement") && c.options.len() >= 2 {
            if let Some(id) = self.preferred {
                if let Some(o) = c.options.iter().find(|o| {
                    o.legal
                        && !o.description.starts_with("Do not")
                        && (o.object_id == Some(id)
                            || (o.object_id.is_none()
                                && g.current_name(id)
                                    .is_some_and(|name| o.description.contains(name.as_str()))))
                }) {
                    self.asked += 1;
                    assert_eq!(Some(c.player), self.chooser);
                    return vec![o.index];
                }
            }
        }
        if self.yes {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.eq_ignore_ascii_case("land"))
            {
                self.choices.push(o.description.clone());
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if c.requirements.len() == 1 && c.requirements[0].legal_targets.contains(&Target::Player(B))
        {
            vec![Target::Player(B)]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_partition(&mut self, _: &GameState, _: &PartitionContext) -> Vec<ObjectId> {
        vec![]
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.private_search && self.yes {
            return c
                .candidates
                .iter()
                .filter(|o| o.legal)
                .take(1)
                .map(|o| o.id)
                .collect();
        }
        First.decide_objects(g, c)
    }
    fn view_cards(&mut self, g: &GameState, p: PlayerId, ids: &[ObjectId], c: &ViewCardsContext) {
        if c.public {
            for &id in ids {
                self.seen
                    .push((p, g.object(id).expect("public card").stable_id));
            }
        }
    }
}
fn third() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.turn_number = 2;
    g.turn.step = None;
    g
}
fn card(t: CardType) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Marker").card_types(vec![t]);
    if t == CardType::Land {
        b.build()
    } else if t == CardType::Creature {
        b.power_toughness(PowerToughness::fixed(2, 2))
            .mana_cost(ManaCost::from_generic(2))
            .build()
    } else {
        b.mana_cost(ManaCost::from_generic(2)).build()
    }
}
fn stock(g: &mut GameState, p: PlayerId, n: usize) {
    let d = card(CardType::Sorcery);
    for _ in 0..n {
        g.create_object_from_definition(&d, p, Zone::Library);
    }
}
fn fixture(g: &mut GameState, name: &str, route: &str, p: PlayerId) -> ObjectId {
    let d = subject(&json!({"route":route,"faces":[name]})).remove(0);
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn reflection(g: &mut GameState, p: PlayerId) -> ObjectId {
    fixture(g, "Thought Reflection", "thought-reflection", p)
}
fn src(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, Zone::Battlefield)
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn key(g: &GameState, id: ObjectId) -> StableId {
    g.object(id).unwrap().stable_id
}
fn zone(g: &GameState, id: StableId) -> Zone {
    g.object(g.find_object_by_stable_id(id).unwrap())
        .unwrap()
        .zone
}
fn draws(g: &GameState, p: PlayerId) -> usize {
    g.turn_store.turn_history.cards_drawn_by_player(p) as usize
}
fn resolve(g: &mut GameState, dm: &mut Dm) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn draw(g: &mut GameState, p: PlayerId, n: i32, dm: &mut Dm) {
    g.refresh_continuous_state().unwrap();
    let origin = g.create_object_from_definition(&card(CardType::Artifact), p, Zone::Battlefield);
    g.push_to_stack(StackEntry::ability(origin, p, vec![Effect::draw(n)]));
    resolve(g, dm);
}
fn drain(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|t| t.source == id);
    q
}
fn put(g: &mut GameState, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(&card(CardType::Instant), p, Zone::Library);
    g.move_object_by_effect(x, Zone::Hand).unwrap()
}
fn program(g: &mut GameState, c: &Case, id: ObjectId, last: bool) {
    let mut list = c
        .def
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(a) => Some((i, a.effects.clone())),
            AbilityKind::Triggered(a) => Some((i, a.effects.clone())),
            _ => None,
        });
    let (i, e) = if last { list.next_back() } else { list.next() }.expect("printed ability");
    g.push_to_stack(StackEntry::ability(id, A, e).with_ability_index(i));
}
fn spell(g: &mut GameState, c: &Case, t: Vec<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(t));
}
fn parley(c: &Case) {
    for mill in 0..=usize::from(c.id == 15119) {
        let mut g = game();
        let mut dm = Dm {
            yes: mill == 1,
            dakra: c.id == 15119,
            ..Default::default()
        };
        let mut ids = vec![];
        for p in [A, B] {
            stock(&mut g, p, 3);
            let id = g.create_object_from_definition(
                &card(if p == A {
                    CardType::Creature
                } else {
                    CardType::Land
                }),
                p,
                Zone::Library,
            );
            ids.push((p, key(&g, id)));
        }
        if c.def.spell_effect.is_some() && c.def.card.card_types.contains(&CardType::Sorcery) {
            spell(&mut g, c, vec![]);
        } else {
            let id = src(&mut g, c);
            program(&mut g, c, id, false);
            if c.id == 57528 {
                g.move_object_by_effect(id, Zone::Exile).unwrap();
            }
        }
        resolve(&mut g, &mut dm);
        for (p, id) in ids {
            assert!(
                dm.seen.iter().any(|(viewer, k)| *k == id && *viewer != p),
                "other player must see the revealed top card"
            );
            assert_eq!(
                zone(&g, id),
                if mill == 1 {
                    Zone::Graveyard
                } else {
                    Zone::Hand
                }
            );
            assert_eq!(draws(&g, p), 1 - mill);
            if mill == 0 {
                assert!(
                    g.player(p)
                        .unwrap()
                        .hand
                        .contains(&g.find_object_by_stable_id(id).unwrap())
                );
            }
        }
    }
}
fn seen(c: &Case) {
    for alternate in [false, true] {
        let mut g = game();
        let mut dm = Dm::default();
        stock(&mut g, A, 5);
        stock(&mut g, B, 5);
        put(&mut g, A);
        let t = if !alternate {
            if matches!(c.id, 69335 | 69336) {
                CardType::Creature
            } else {
                CardType::Sorcery
            }
        } else if c.id == 20786 {
            CardType::Creature
        } else if matches!(c.id, 69335 | 69336 | 34793) {
            CardType::Instant
        } else {
            CardType::Land
        };
        let top = g.create_object_from_definition(&card(t), A, Zone::Library);
        let stable = key(&g, top);
        let mut expected = Zone::Hand;
        let mut n = 1;
        match c.id {
            20786 => {
                src(&mut g, c);
                draw(&mut g, A, 1, &mut dm);
                if alternate {
                    expected = Zone::Graveyard;
                    n = 0;
                }
            }
            69335 | 69336 => {
                spell(&mut g, c, vec![]);
                resolve(&mut g, &mut dm);
                if alternate {
                    expected = Zone::Library;
                    n = 0;
                    assert_eq!(g.player(A).unwrap().library.last(), Some(&top));
                }
            }
            _ => {
                let id = src(&mut g, c);
                if c.id == 34793 {
                    if alternate {
                        reflection(&mut g, A);
                    }
                    let current = g.counter_count(id, CounterType::Loyalty);
                    if current < 5 {
                        g.add_counters(id, CounterType::Loyalty, 5 - current)
                            .unwrap();
                    }
                }
                program(&mut g, c, id, c.id == 34793);
                resolve(&mut g, &mut dm);
                match c.id {
                    19053 => {
                        n = 0;
                        assert_eq!(draws(&g, B), 0);
                        assert_eq!(hand(&g, B), 1);
                    }
                    22331 | 59360 => {
                        if !alternate {
                            expected = Zone::Graveyard;
                        }
                    }
                    68098 => {
                        if alternate {
                            expected = Zone::Battlefield;
                            n = 0;
                            assert!(g.is_tapped(g.find_object_by_stable_id(stable).unwrap()));
                        }
                    }
                    34793 => {
                        assert_eq!(
                            g.counter_count(id, CounterType::Loyalty),
                            if alternate { 5 } else { 3 }
                        );
                        if alternate {
                            n = 2;
                        }
                    }
                    _ => panic!(),
                }
            }
        }
        assert_eq!(
            dm.seen.iter().any(|(v, k)| *v == B && *k == stable),
            !(c.id == 34793 && alternate)
        );
        assert_eq!(draws(&g, A), n);
        assert_eq!(zone(&g, stable), expected);
    }
}
fn compete(c: &Case) {
    for native_first in [true, false] {
        let mut g = game();
        let id = g.create_object_from_definition(
            &c.def,
            if c.id == 31737 { B } else { A },
            Zone::Battlefield,
        );
        let empty = matches!(c.id, 39223 | 47221);
        if !empty {
            stock(&mut g, A, 8);
        }
        if c.id == 73520 {
            g.player_mut(A).unwrap().speed = Some(4);
        }
        if c.id == 3201 {
            g.add_counters(id, CounterType::Quest, 6).unwrap();
        }
        let other = match c.id {
            39223 => fixture(&mut g, "Ormos, Archive Keeper", "ormos-archive-keeper", A),
            47221 => fixture(&mut g, "Living Conundrum", "living-conundrum", A),
            31737 => reflection(&mut g, A),
            _ => fixture(&mut g, "Hullbreacher", "hullbreacher", B),
        };
        let mut dm = Dm {
            yes: true,
            chooser: Some(A),
            preferred: Some(if native_first { id } else { other }),
            ..Default::default()
        };
        draw(&mut g, A, 1, &mut dm);
        assert_eq!(
            dm.asked, 1,
            "drawing player selects the first applicable replacement"
        );
        assert_eq!(draws(&g, A), 0);
        if empty {
            let ormos = if c.id == 47221 { id } else { other };
            assert_eq!(
                g.counter_count(ormos, P),
                if native_first == (id == ormos) { 5 } else { 0 }
            );
            assert!(!g.player(A).unwrap().attempted_draw_from_empty_library);
        } else {
            let treasures = g
                .battlefield
                .iter()
                .filter(|&&x| {
                    g.current_has_subtype(x, Subtype::Treasure)
                        && g.current_controller(x) == Some(B)
                })
                .count();
            if c.id == 3201 {
                assert_eq!(treasures, usize::from(!native_first));
                assert_eq!(hand(&g, A), usize::from(native_first));
            } else {
                assert_eq!(
                    treasures,
                    if (c.id == 31737) == native_first {
                        1
                    } else {
                        2
                    }
                );
            }
        }
    }
}
fn words(c: &Case) {
    for first in [true, false] {
        let mut g = game();
        stock(&mut g, A, 5);
        put(&mut g, B);
        let native = src(&mut g, c);
        let other = if c.id == 75934 {
            fixture(&mut g, "Words of Wilding", "words-of-wilding", A)
        } else {
            fixture(&mut g, "Words of Worship", "words-of-worship", A)
        };
        let mut dm = Dm {
            yes: true,
            chooser: Some(A),
            preferred: Some(if first { native } else { other }),
            ..Default::default()
        };
        g.create_object_from_definition(&card(CardType::Artifact), B, Zone::Battlefield);
        for id in [native, other] {
            super::myriad::fund(&mut g, "1");
            g.turn.priority_player = Some(A);
            let act = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
                .expect("printed Words activation");
            super::myriad::act(&mut g, A, act, &mut dm).unwrap();
            resolve(&mut g, &mut dm);
        }
        for n in 1..=3 {
            draw(&mut g, A, 1, &mut dm);
            let native_used = n >= 2 || first;
            let other_used = n >= 2 || !first;
            let life = if c.id == 75934 {
                native_used
            } else {
                other_used
            };
            assert_eq!(g.player(A).unwrap().life, if life { 25 } else { 20 });
            let bears = g
                .battlefield
                .iter()
                .filter(|&&x| g.current_has_subtype(x, Subtype::Bear))
                .count();
            match c.id {
                75930 => assert_eq!(g.player(B).unwrap().life, if native_used { 18 } else { 20 }),
                75931 => assert_eq!(hand(&g, B), usize::from(!native_used)),
                75932 => assert_eq!(bears, usize::from(native_used)),
                75933 => assert_eq!(hand(&g, B), 1 + usize::from(native_used)),
                75934 => assert_eq!(bears, usize::from(other_used)),
                _ => unreachable!(),
            }
            assert_eq!(draws(&g, A), usize::from(n == 3));
        }
        assert_eq!(dm.asked, 1);
    }
}
fn collector(c: &Case) {
    for alt in [false, true] {
        let mut g = third();
        for p in [A, B, C] {
            stock(&mut g, p, 8);
        }
        let id = src(&mut g, c);
        let mut dm = Dm::default();
        match c.id {
            1725 | 45817 => {
                let second = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
                dm.preferred = Some(if alt { id } else { second });
                dm.chooser = Some(C);
                draw(&mut g, C, if c.id == 1725 { 3 } else { 1 }, &mut dm);
                assert_eq!(dm.asked, 1);
                let a = alt == (c.id == 1725);
                assert_eq!(
                    (hand(&g, A), hand(&g, B), hand(&g, C)),
                    (usize::from(a), usize::from(!a), usize::from(c.id == 1725))
                );
            }
            1726 => {
                g.create_object_from_definition(&c.def, B, Zone::Battlefield);
                g.push_to_stack(StackEntry::ability(
                    id,
                    A,
                    vec![
                        Effect::draw(3),
                        Effect::target_draws(3, PlayerFilter::Specific(B)),
                    ],
                ));
                resolve(&mut g, &mut dm);
                assert_eq!((hand(&g, A), hand(&g, B)), (2, 2));
            }
            1724 | 1728 => {
                if c.id == 1724 {
                    put(&mut g, B);
                    put(&mut g, B);
                } else {
                    g.push_to_stack(StackEntry::ability(
                        id,
                        B,
                        vec![Effect::draw(1), Effect::draw(1)],
                    ));
                    resolve(&mut g, &mut dm);
                }
                assert_eq!((hand(&g, A), hand(&g, B)), (0, 2));
                draw(&mut g, B, 2, &mut dm);
                assert_eq!((hand(&g, A), hand(&g, B)), (1, 3));
            }
            1723 | 1727 => {
                if alt {
                    reflection(&mut g, B);
                }
                draw(&mut g, B, 2, &mut dm);
                assert_eq!(hand(&g, A), 1);
                assert_eq!(hand(&g, B), if alt { 2 } else { 1 });
            }
            _ => unreachable!(),
        }
    }
}
fn separate(c: &Case) {
    for alt in [false, true] {
        let mut g = game();
        stock(&mut g, A, 15);
        src(&mut g, c);
        let mut dm = Dm::default();
        let (amount, count) = match c.id {
            7095 | 7096 => {
                if c.id == 7096 {
                    src(&mut g, c);
                }
                if alt {
                    put(&mut g, A);
                }
                let n = if c.id == 7095 { 2 } else { 1 };
                (n, if alt { n } else { 3 })
            }
            10622 => {
                if alt {
                    put(&mut g, A);
                }
                (3, if alt { 3 } else { 0 })
            }
            51148 | 51149 | 51150 => {
                if c.id != 51148 {
                    reflection(&mut g, A);
                }
                if alt {
                    put(&mut g, A);
                    put(&mut g, A);
                }
                (
                    2,
                    (if alt { 2 } else { 3 }) * if c.id == 51148 { 1 } else { 2 },
                )
            }
            73518 | 73522 => {
                g.player_mut(A).unwrap().speed = Some(if alt { 4 } else { 3 });
                if c.id == 73522 {
                    reflection(&mut g, A);
                }
                (
                    3,
                    (if alt { 6 } else { 3 }) * if c.id == 73522 { 2 } else { 1 },
                )
            }
            _ => unreachable!(),
        };
        let old = hand(&g, A);
        draw(&mut g, A, amount, &mut dm);
        assert_eq!(draws(&g, A), count as usize);
        if c.id == 10622 {
            assert_eq!(g.player(A).unwrap().graveyard.len(), 3);
            assert_eq!(hand(&g, A), old);
        } else {
            assert_eq!(hand(&g, A), old + count as usize);
        }
        if matches!(c.id, 7095 | 7096) {
            assert_eq!(g.player(A).unwrap().life, 20 - (count - amount));
        }
    }
}
fn empty(c: &Case) {
    let mut g = game();
    let mut dm = Dm {
        yes: true,
        ..Default::default()
    };
    if c.id == 49268 {
        stock(&mut g, A, 3);
        spell(&mut g, c, vec![Target::Player(B)]);
        resolve(&mut g, &mut dm);
        draw(&mut g, B, 1, &mut dm);
        assert_eq!((hand(&g, A), hand(&g, B)), (1, 0));
        assert!(!g.player(B).unwrap().attempted_draw_from_empty_library);
        return;
    }
    if c.id == 57336 {
        fixture(
            &mut g,
            "Maralen of the Mornsong",
            "maralen-of-the-mornsong",
            A,
        );
        let x = put(&mut g, A);
        let k = key(&g, x);
        spell(&mut g, c, vec![]);
        resolve(&mut g, &mut dm);
        assert_eq!(zone(&g, k), Zone::Library);
        assert_eq!(draws(&g, A), 0);
        return;
    }
    let id = src(&mut g, c);
    match c.id {
        23030 | 34831 => {
            stock(&mut g, A, 1);
            program(&mut g, c, id, c.id == 34831);
            if c.id == 34831 {
                g.move_object_by_effect(id, Zone::Exile).unwrap();
            }
            resolve(&mut g, &mut dm);
            assert_eq!(draws(&g, A), 1);
            // WinTheGameEffect eliminates the opponents immediately. It does
            // not set the surviving player's has_won flag.
            assert!(g.player(B).unwrap().has_lost);
            assert!(g.player(A).unwrap().is_in_game());
            if c.id == 23030 {
                let mut ordinary = game();
                src(&mut ordinary, c);
                draw(&mut ordinary, A, 1, &mut dm);
                assert!(
                    ordinary
                        .player(A)
                        .unwrap()
                        .attempted_draw_from_empty_library
                );
                ironsmith::check_and_apply_sbas(&mut ordinary, &mut TriggerQueue::new()).unwrap();
                assert!(ordinary.player(A).unwrap().has_lost);
            }
            return;
        }
        38528 => {
            stock(&mut g, A, 3);
            program(&mut g, c, id, false);
            resolve(&mut g, &mut dm);
            assert_eq!(g.exile.len(), 3);
            ironsmith::check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
            assert!(!g.player(A).unwrap().has_lost);
            draw(&mut g, A, 1, &mut dm);
            assert!(g.player(A).unwrap().attempted_draw_from_empty_library);
            ironsmith::check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
            assert!(g.player(A).unwrap().has_lost);
            return;
        }
        39224 | 47220 | 47222 => {
            if c.id == 47220 {
                put(&mut g, A);
                assert_eq!(g.counter_count(id, P), 0);
                assert_eq!(draws(&g, A), 0);
            }
            stock(&mut g, A, 1);
            draw(&mut g, A, 3, &mut dm);
            assert_eq!(draws(&g, A), 1);
            if c.id != 39224 {
                assert_eq!(g.counter_count(id, P), 10);
            }
        }
        40749 | 40750 => {
            if c.id == 40750 {
                stock(&mut g, A, 3);
                fixture(&mut g, "Hullbreacher", "hullbreacher", B);
            }
            for p in [A, B] {
                draw(&mut g, p, 1, &mut dm);
                assert!(!g.player(p).unwrap().attempted_draw_from_empty_library);
                assert_eq!(hand(&g, p), 0);
            }
            assert!(
                !g.battlefield
                    .iter()
                    .any(|&o| g.current_has_subtype(o, Subtype::Treasure))
            );
            if c.id == 40750 {
                g.move_object_by_effect(id, Zone::Exile).unwrap();
                draw(&mut g, A, 1, &mut dm);
                assert!(
                    g.battlefield
                        .iter()
                        .any(|&o| g.current_has_subtype(o, Subtype::Treasure))
                );
            }
        }
        _ => {
            dm.preferred = Some(id);
            dm.chooser = Some(A);
            let mut baseline = game();
            draw(&mut baseline, A, 1, &mut Dm::default());
            assert!(
                baseline
                    .player(A)
                    .unwrap()
                    .attempted_draw_from_empty_library
            );
            draw(&mut g, A, 1, &mut dm);
            assert!(g.exile.is_empty());
            assert_eq!(draws(&g, A), 0);
            if c.id == 21283 {
                stock(&mut g, A, 1);
                draw(&mut g, A, 1, &mut dm);
                assert_eq!(g.exile.len(), 1);
            }
        }
    }
    assert!(!g.player(A).unwrap().attempted_draw_from_empty_library);
}
fn replaced(c: &Case) {
    let mut g = game();
    let id = src(&mut g, c);
    let observer = fixture(&mut g, "Lorescale Coatl", "lorescale-coatl", A);
    if c.id == 3200 {
        g.add_counters(id, CounterType::Quest, 6).unwrap();
    }
    let mut dm = Dm {
        yes: true,
        preferred: Some(id),
        chooser: Some(A),
        ..Default::default()
    };
    if c.id == 48251 {
        stock(&mut g, A, 4);
    } else {
        for _ in 0..3 {
            g.create_object_from_definition(&card(CardType::Land), A, Zone::Library);
            stock(&mut g, A, 1);
        }
    }
    let n = if c.id == 48251 { 1 } else { 2 };
    draw(&mut g, A, n, &mut dm);
    assert_eq!(draws(&g, A), 0);
    assert_eq!(drain(&mut g, observer).entries.len(), 0);
    if c.id == 48251 {
        assert_eq!(hand(&g, A), 0);
        assert_eq!(g.player(A).unwrap().library.len(), 4);
        assert_eq!(
            dm.seen
                .iter()
                .filter(|e| e.0 == B)
                .map(|e| e.1)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            4
        );
    } else {
        assert_eq!(hand(&g, A), 2);
        if c.id != 3200 {
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .iter()
                    .all(|&x| g.current_card_types(x).unwrap().contains(&CardType::Land))
            );
        }
    }
}
fn second(c: &Case) {
    let mut g = game();
    let mut dm = Dm {
        yes: true,
        ..Default::default()
    };
    stock(&mut g, A, 10);
    stock(&mut g, B, 10);
    if c.id == 32037 {
        for p in [A, B] {
            draw(&mut g, p, 1, &mut dm);
        }
        let id = src(&mut g, c);
        for p in [A, B] {
            draw(&mut g, p, 2, &mut dm);
            let mut q = drain(&mut g, id);
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            resolve(&mut g, &mut dm);
            assert_eq!(g.player(p).unwrap().library.len(), 6);
        }
        return;
    }
    if c.id == 4049 {
        let id = src(&mut g, c);
        let x = creature(&mut g, "Wearer", 2, 2);
        draw(&mut g, A, 2, &mut dm);
        assert!(g.attach_object_to_target(id, AttachmentTarget::Object(x)));
        g.refresh_continuous_state().unwrap();
        draw(&mut g, A, 2, &mut dm);
        let mut q = drain(&mut g, x);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        resolve(&mut g, &mut dm);
        assert_eq!(g.counter_count(x, P), 1);
        return;
    }
    if c.id == 24070 {
        let x = creature(&mut g, "Recipient", 2, 2);
        put(&mut g, A);
        put(&mut g, A);
        draw(&mut g, A, 1, &mut dm);
        spell(&mut g, c, vec![Target::Object(x)]);
        resolve(&mut g, &mut dm);
        assert_eq!(g.current_power(x), Some(4));
        assert!(g.object_has_ability(x, &StaticAbility::trample()));
        return;
    }
    let id = src(&mut g, c);
    let p = g.current_power(id);
    let t = g.current_toughness(id);
    put(&mut g, A);
    put(&mut g, A);
    for n in 1..=2 {
        draw(&mut g, A, 1, &mut dm);
        let on = n == 2;
        match c.id {
            3198 | 3199 => {
                let mut trial = g.clone();
                trial.turn.phase = Phase::Ending;
                trial.turn.step = Some(Step::End);
                let mut q = TriggerQueue::new();
                generate_and_queue_step_triggers(&mut trial, &mut q);
                assert_eq!(
                    q.entries.iter().filter(|e| e.source == id).count(),
                    usize::from(on)
                );
            }
            22272 | 41871 => assert_eq!(g.current_power(id), Some(p.unwrap() + 2 * i32::from(on))),
            27503 => {
                assert_eq!(
                    g.current_toughness(id),
                    Some(t.unwrap() + 2 * i32::from(on))
                );
                assert_eq!(g.object_has_ability(id, &StaticAbility::vigilance()), on);
            }
            35586 => assert_eq!(g.can_be_blocked(id), !on),
            61668 => assert_eq!(
                g.object_has_ability(id, &StaticAbility::double_strike()),
                on
            ),
            _ => unreachable!(),
        }
    }
}
fn notdraw(c: &Case) {
    let mut g = game();
    let id = src(&mut g, c);
    let p = if matches!(c.id, 44847 | 47092 | 52360 | 71284 | 76271 | 77026) {
        B
    } else {
        A
    };
    stock(&mut g, p, 5);
    put(&mut g, p);
    put(&mut g, p);
    assert_eq!(draws(&g, p), 0);
    assert_eq!(drain(&mut g, id).entries.len(), 0);
    let mut dm = Dm::default();
    draw(&mut g, p, 2, &mut dm);
    assert_eq!(draws(&g, p), 2);
    assert_eq!(
        drain(&mut g, id).entries.len(),
        if c.id == 77026 { 1 } else { 2 },
        "ordinary draws must trigger"
    );
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "parley" => parley(c),
        "seen" => seen(c),
        "compete" => compete(c),
        "words" => words(c),
        "collector" => collector(c),
        "separate" => separate(c),
        "empty" => empty(c),
        "replaced" => replaced(c),
        "second" => second(c),
        "notdraw" => notdraw(c),
        _ => unreachable!(),
    }
}
