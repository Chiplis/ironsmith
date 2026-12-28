//! Public reveals, private looks, and distinct card identities after repeated draws.
use super::*;
use ironsmith::{
    AbilityKind, DecisionMaker, Effect, LegalAction, StackEntry, Step, Subtype, Supertype, Target,
    TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, OrderContext, PartitionContext, SelectObjectsContext,
        SelectOptionsContext, ViewCardsContext,
    },
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    ids::StableId,
};
#[derive(Default)]
struct Choice {
    yes: bool,
    sequence: Vec<bool>,
    pay: usize,
    seen: Vec<StableId>,
    private: Vec<StableId>,
    prefer: Vec<StableId>,
    choices: Vec<Vec<StableId>>,
}
impl DecisionMaker for Choice {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        if !c.can_accept {
            return false;
        }
        if !self.sequence.is_empty() {
            return self.sequence.remove(0);
        }
        if c.description.to_lowercase().contains("pay") && c.description.contains('4') {
            let pay = self.pay > 0;
            self.pay = self.pay.saturating_sub(1);
            return pay;
        }
        self.yes
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c.options.iter().find(|o| {
            o.legal && o.description.to_lowercase().contains("pay") && o.description.contains('4')
        }) {
            if self.pay > 0 {
                self.pay -= 1;
                return vec![o.index];
            }
            return vec![
                c.options
                    .iter()
                    .find(|p| p.legal && p.index != o.index)
                    .unwrap()
                    .index,
            ];
        }
        if !self.yes && c.min == 0 {
            return vec![];
        }
        First.decide_options(g, c)
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if c.is_x_value {
            assert_eq!(
                c.max, 0,
                "Jadzi's fixed alternative cost forbids positive X"
            );
        }
        c.min
    }
    fn decide_partition(&mut self, _: &GameState, _: &PartitionContext) -> Vec<ObjectId> {
        vec![]
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        c.items.iter().rev().map(|v| v.0).collect()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut legal = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect::<Vec<_>>();
        self.choices.push(
            legal
                .iter()
                .map(|&id| g.object(id).unwrap().stable_id)
                .collect(),
        );
        legal.sort_by_key(|&id| {
            self.prefer
                .iter()
                .position(|&s| s == g.object(id).unwrap().stable_id)
                .unwrap_or(usize::MAX)
        });
        legal
            .into_iter()
            .take(
                c.min
                    .max(usize::from(self.yes))
                    .min(c.max.unwrap_or(usize::MAX)),
            )
            .collect()
    }
    fn view_cards(&mut self, g: &GameState, _: PlayerId, ids: &[ObjectId], c: &ViewCardsContext) {
        let seen = if c.public {
            &mut self.seen
        } else {
            &mut self.private
        };
        seen.extend(ids.iter().map(|&i| g.object(i).unwrap().stable_id));
    }
}
fn fixture(route: &str, n: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[n]})).remove(0)
}
fn card(t: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Sample")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build()
}
fn put(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> StableId {
    let id = g.create_object_from_definition(d, p, Zone::Library);
    g.object(id).unwrap().stable_id
}
fn seed(g: &mut GameState, n: usize) -> Vec<StableId> {
    (0..n)
        .map(|_| put(g, A, &card(CardType::Instant)))
        .collect()
}
fn zone(g: &GameState, s: StableId) -> Zone {
    g.object(g.find_object_by_stable_id(s).unwrap())
        .unwrap()
        .zone
}
fn library(g: &GameState, p: PlayerId) -> Vec<StableId> {
    g.player(p)
        .unwrap()
        .library
        .iter()
        .rev()
        .map(|&i| g.object(i).unwrap().stable_id)
        .collect()
}
fn resolve(g: &mut GameState, dm: &mut Choice) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn draw(g: &mut GameState, n: i32, dm: &mut Choice) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, A, vec![Effect::draw(n)]));
    resolve(g, dm);
}
fn push(g: &mut GameState, c: &Case) -> ObjectId {
    let spell = matches!(
        c.id,
        930 | 2728 | 7723 | 12549 | 26226 | 26228 | 26243 | 39040 | 39041 | 48340 | 49084 | 66411
    );
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if spell || c.id == 26221 {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    if c.id == 58208 {
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let mut q = TriggerQueue::new();
        generate_and_queue_step_triggers(g, &mut q);
        put_triggers_on_stack_with_dm(g, &mut q, &mut Choice::default()).unwrap();
        assert_eq!(g.stack.len(), 1);
        return src;
    }
    let mut entry = if spell {
        StackEntry::new(src, A)
    } else {
        let idx = usize::from(matches!(c.id, 1362 | 56908 | 66563 | 73453));
        let (i, e) = c
            .def
            .abilities
            .iter()
            .enumerate()
            .filter_map(|(i, a)| match &a.kind {
                AbilityKind::Activated(a) if c.scenario != "jadzi" => Some((i, a.effects.clone())),
                AbilityKind::Triggered(a) => Some((i, a.effects.clone())),
                _ => None,
            })
            .nth(idx)
            .unwrap();
        StackEntry::ability(src, A, e).with_ability_index(i)
    };
    if matches!(c.id, 26221 | 26243) {
        g.object_mut(src).unwrap().x_value = Some(6);
        entry.x_value = Some(6);
    }
    if matches!(c.id, 49084 | 66411) {
        entry.targets = vec![Target::Player(A)]
    }
    g.push_to_stack(entry);
    src
}
fn stay(c: &Case) {
    use CardType::*;
    let p = if c.id == 58208 { B } else { A };
    for mode in 0..match c.id {
        51249 => 4,
        16387 | 39997 => 2,
        25773 | 56060 | 57093 | 58208 | 60857 | 68805 => 1,
        _ => 2,
    } {
        let mut g = game();
        g.turn.active_player = p;
        for d in &c.faces {
            g.register_linked_face_definition(d)
        }
        let eligible = mode > 0;
        let d = match c.id {
            56908 if eligible => CardDefinitionBuilder::new(CardId::new(), "Snow sample")
                .card_types(vec![Land])
                .supertypes(vec![Supertype::Snow])
                .build(),
            25773 => card(Creature),
            18772 | 33498 | 48014 | 48015 => card(if eligible { Land } else { Instant }),
            44524 => card(if eligible { Instant } else { Creature }),
            66563 => card(Instant),
            51249 => card(if mode >= 2 { Creature } else { Instant }),
            _ => card(if eligible && c.id != 16387 {
                Creature
            } else {
                Instant
            }),
        };
        let d = if c.id == 16387 { card(Land) } else { d };
        put(&mut g, p, &card(Artifact));
        let top = put(&mut g, p, &d);
        let src = push(&mut g, c);
        let mut dm = Choice {
            yes: match c.id {
                16387 => eligible,
                51249 => mode == 1 || mode == 3,
                25773 => true,
                2866 | 17817 | 18772 | 33498 | 44524 | 56908 => !eligible,
                _ => false,
            },
            ..Default::default()
        };
        if c.id == 51249 && mode == 2 {
            dm.sequence = vec![true, false];
        }
        resolve(&mut g, &mut dm);
        let public = matches!(c.id, 2866 | 39997 | 56060 | 58208)
            || c.id == 16387 && eligible
            || c.id == 51249 && mode == 3;
        assert_eq!(dm.seen.contains(&top), public);
        if c.id == 51249 {
            assert_eq!(
                g.counter_count(src, CounterType::Quest),
                u32::from(mode == 3)
            );
        }
        if c.id == 58208 {
            assert!(g.current_card_types(src).unwrap().contains(&Enchantment));
        }
        if matches!(c.id, 48014 | 48015) {
            assert_eq!(zone(&g, top), Zone::Hand)
        } else if c.id == 39997 && eligible {
            assert_eq!(zone(&g, top), Zone::Battlefield)
        } else {
            assert_eq!(library(&g, p)[0], top);
            if matches!(c.id, 33498 | 57093 | 68805) {
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Draw);
                ironsmith::turn::execute_draw_step(&mut g).unwrap();
                assert_eq!(zone(&g, top), Zone::Hand);
            }
        }
    }
}
fn group(c: &Case) {
    for legal in [false, true] {
        let mut g = game();
        let n = match c.id {
            7723 => 3,
            930 => 4,
            _ => 5,
        };
        let bottom = put(&mut g, A, &card(CardType::Artifact));
        let knight = CardDefinitionBuilder::new(CardId::new(), "Knight")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Knight])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        if c.id == 353 {
            for _ in 0..3 {
                g.create_object_from_definition(&knight, A, Zone::Battlefield);
            }
        }
        let d = match c.id {
            23409 if legal => fixture("forest", "Forest"),
            48340 if legal => card(CardType::Instant),
            48340 => card(CardType::Creature),
            _ if legal => knight,
            _ => card(CardType::Instant),
        };
        let batch = (0..n).map(|_| put(&mut g, A, &d)).collect::<Vec<_>>();
        let mut dm = Choice {
            yes: c.id == 353,
            ..Default::default()
        };
        if c.id == 23409 {
            dm.sequence = vec![true];
        }
        push(&mut g, c);
        resolve(&mut g, &mut dm);
        assert_eq!(
            library(&g, A)[0],
            bottom,
            "the unexamined card should be on top"
        );
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            usize::from(c.id == 353 && legal)
        );
        assert!(
            batch
                .iter()
                .all(|&s| matches!(zone(&g, s), Zone::Library | Zone::Hand))
        );
        if c.id == 7723 {
            assert_eq!(g.player(A).unwrap().life, 23)
        }
        if c.id == 930 {
            assert!(batch.iter().all(|s| dm.seen.contains(s)));
        }
    }
}
fn all(c: &Case) {
    let mut g = game();
    let first = if c.id == 26226 {
        let b = seed(&mut g, 1)[0];
        put(&mut g, A, &card(CardType::Creature));
        Some(b)
    } else {
        None
    };
    let cards = seed(&mut g, 3);
    let before = library(&g, A);
    let mut dm = Choice::default();
    push(&mut g, c);
    resolve(&mut g, &mut dm);
    for s in cards {
        assert!(dm.seen.contains(&s));
        assert_eq!(
            zone(&g, s),
            if c.id == 26243 {
                Zone::Graveyard
            } else {
                Zone::Library
            }
        );
    }
    if let Some(b) = first {
        assert_eq!(library(&g, A)[0], b);
        assert!(dm.seen.contains(&before[3]) && !dm.seen.contains(&b));
        assert_eq!(zone(&g, before[3]), Zone::Library);
    }
}
fn crusher(c: &Case) {
    let mut g = game();
    let stop = seed(&mut g, 1)[0];
    let lands = (0..4)
        .map(|_| put(&mut g, A, &card(CardType::Land)))
        .collect::<Vec<_>>();
    let mut dm = Choice::default();
    push(&mut g, c);
    resolve(&mut g, &mut dm);
    assert_eq!(library(&g, A), vec![stop]);
    assert!(dm.seen.contains(&stop));
    for s in lands {
        assert!(dm.seen.contains(&s));
        assert_eq!(zone(&g, s), Zone::Graveyard);
    }
}
fn ordered(c: &Case) {
    let mut g = game();
    let n = if c.id == 49084 { 2 } else { 3 };
    let items = seed(&mut g, 2 * n);
    push(&mut g, c);
    resolve(&mut g, &mut Choice::default());
    for (i, s) in items.into_iter().rev().enumerate() {
        assert_eq!(
            zone(&g, s),
            if (i < n) == (c.id == 49084) {
                Zone::Graveyard
            } else {
                Zone::Hand
            }
        );
    }
}
fn vault(c: &Case) {
    let mut g = game();
    seed(&mut g, 12);
    let before = library(&g, A);
    let pay = usize::from(c.id == 39041);
    let mut dm = Choice {
        sequence: vec![true; pay],
        ..Default::default()
    };
    push(&mut g, c);
    resolve(&mut g, &mut dm);
    assert_eq!(g.player(A).unwrap().life, 20 - pay as i32);
    let after = library(&g, A);
    assert_eq!(after.len(), 12);
    for s in &before[pay * 5..pay * 5 + 5] {
        assert!(after[..5].contains(s));
    }
    assert!(dm.seen.is_empty());
}
fn replacement(c: &Case) {
    let mut g = game();
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let items = seed(&mut g, 6);
    g.refresh_continuous_state().unwrap();
    let mut dm = Choice {
        yes: true,
        ..Default::default()
    };
    draw(&mut g, 2, &mut dm);
    for group in items.chunks(3) {
        assert_eq!(
            group.iter().filter(|&&s| zone(&g, s) == Zone::Hand).count(),
            1
        );
        let remainder = if c.id == 71225 {
            Zone::Graveyard
        } else {
            Zone::Library
        };
        assert_eq!(
            group.iter().filter(|&&s| zone(&g, s) == remainder).count(),
            2
        );
    }
    assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 0);
    assert!(dm.seen.is_empty());
}
fn approach(c: &Case) {
    for n in [0usize, 3, 6, 9] {
        let mut g = game();
        seed(&mut g, n);
        let before = library(&g, A);
        let id = push(&mut g, c);
        let s = g.object(id).unwrap().stable_id;
        let mut dm = Choice::default();
        resolve(&mut g, &mut dm);
        let mut expected = before;
        expected.insert(n.min(6), s);
        assert_eq!(library(&g, A), expected);
        assert!(dm.seen.is_empty() && dm.private.is_empty());
    }
}
fn jadzi(c: &Case) {
    if c.id == 34924 {
        for removed in [false, true] {
            let mut g = game();
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            g.create_object_from_definition(&card(CardType::Instant), A, Zone::Hand);
            let action = |g: &GameState, id| {
                ironsmith::compute_legal_actions(g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
            };
            assert!(action(&g, id).is_none());
            let id = g.move_object_by_effect(id, Zone::Battlefield).unwrap();
            let s = g.object(id).unwrap().stable_id;
            let act = action(&g, id).unwrap();
            super::myriad::act(&mut g, A, act, &mut First).unwrap();
            assert!(g.player(A).unwrap().hand.is_empty());
            if removed {
                g.move_object_by_effect(id, Zone::Graveyard).unwrap();
            }
            resolve(&mut g, &mut Choice::default());
            assert_eq!(
                zone(&g, s),
                if removed { Zone::Graveyard } else { Zone::Hand }
            );
        }
        return;
    }
    let mut g = game();
    g.turn.active_player = B;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    g.player_mut(A).unwrap().lands_played_this_turn = 1;
    g.player_mut(A).unwrap().mana_pool.colorless = 3;
    let d = match c.id {
        34922 => fixture("forest", "Forest"),
        34919 => fixture("walking-ballista", "Walking Ballista"),
        _ => fixture("grizzly-bears", "Grizzly Bears"),
    };
    let top = put(&mut g, A, &d);
    push(&mut g, c);
    let mut dm = Choice {
        yes: c.id != 34925,
        ..Default::default()
    };
    resolve(&mut g, &mut dm);
    assert!(dm.seen.contains(&top));
    match c.id {
        34925 => assert_eq!(library(&g, A), vec![top]),
        34922 => {
            assert_eq!(zone(&g, top), Zone::Battlefield);
            assert_eq!(g.player(A).unwrap().lands_played_this_turn, 1);
        }
        _ => {
            assert_eq!(zone(&g, top), Zone::Stack);
            assert_eq!(g.players[0].mana_pool.colorless, 2);
            if c.id == 34919 {
                assert_eq!(g.stack.last().unwrap().x_value.unwrap_or(0), 0);
            }
        }
    }
}
fn sylvan(c: &Case) {
    for variant in 0..match c.id {
        64783 => 2,
        64788 => 3,
        _ => 1,
    } {
        let mut g = game();
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let copies = if c.id == 64784 { 2 } else { 1 };
        for _ in 0..copies {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        }
        let old = g.create_object_from_definition(&card(CardType::Instant), A, Zone::Hand);
        let old = g.object(old).unwrap().stable_id;
        seed(&mut g, 10);
        let mut dm = Choice {
            yes: true,
            pay: if c.id == 64788 { variant } else { 0 },
            ..Default::default()
        };
        if c.id == 64782 {
            dm.prefer.push(library(&g, A)[0]);
            draw(&mut g, 1, &mut dm);
        }
        if c.id == 64783 && variant == 0 {
            // No actual draws remain after a mandatory draw replacement.
            g.create_object_from_definition(
                &fixture("underrealm-lich", "Underrealm Lich"),
                A,
                Zone::Battlefield,
            );
        }
        g.refresh_continuous_state().unwrap();
        g.turn.step = Some(Step::Draw);
        let normal_draw = library(&g, A)[0];
        ironsmith::turn::execute_draw_step_with(&mut g, &mut dm).unwrap();
        if c.id == 64783 {
            assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A) as usize, variant,
                "actual draws before Sylvan Library resolves");
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        }
        let mut q = TriggerQueue::new();
        generate_and_queue_step_triggers(&mut g, &mut q);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        assert_eq!(g.stack.len(), copies);
        if c.id == 64783 && variant == 1 {
            // Make the two optional draws legal but replace both. A prohibition
            // would forbid accepting the option at all (CR 121.2b, 121.3).
            g.create_object_from_definition(
                &fixture("underrealm-lich", "Underrealm Lich"),
                A,
                Zone::Battlefield,
            );
            g.refresh_continuous_state().unwrap();
        }
        if c.id == 64782 {
            dm.prefer.push(library(&g, A)[0]);
            draw(&mut g, 1, &mut dm);
        }
        let before = g.player(A).unwrap().hand.len();
        for i in 0..copies {
            resolve(&mut g, &mut dm);
            assert_eq!(g.stack.len(), copies - i - 1);
            assert_eq!(zone(&g, old), Zone::Hand);
            if c.id == 64783 {
                assert_eq!(
                    g.turn_store.turn_history.cards_drawn_by_player(A) as usize,
                    variant
                );
                assert_eq!(
                    g.player(A).unwrap().hand.len(),
                    // Both replacement cards remain in hand. Only the
                    // unreplaced draw, if any, goes back on top.
                    4 - variant
                );
                assert_eq!(g.player(A).unwrap().life, 20);
                if variant == 1 {
                    assert_eq!(library(&g, A)[0], normal_draw);
                }
            } else {
                assert_eq!(g.player(A).unwrap().hand.len(), before + variant);
                assert_eq!(g.player(A).unwrap().life, 20 - 4 * variant as i32);
                if c.id == 64782 {
                    for s in &dm.prefer {
                        assert!(library(&g, A)[..2].contains(s));
                    }
                }
                if c.id == 64784 {
                    assert_eq!(
                        g.turn_store.turn_history.cards_drawn_by_player(A) as usize,
                        1 + 2 * (i + 1)
                    );
                }
                if c.id == 64786 {
                    // One uninterrupted resolution must present all three drawn cards as eligible.
                    assert!(dm.choices.iter().any(|v| v.len() == 3 && !v.contains(&old)));
                }
            }
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "library" => sylvan(c),
        "jadzi" => jadzi(c),
        "stay" => stay(c),
        "group" => group(c),
        "all" => all(c),
        "crusher" => crusher(c),
        "ordered" => ordered(c),
        "vault" => vault(c),
        "replacement" => replacement(c),
        "approach" => approach(c),
        _ => unreachable!(),
    }
}
