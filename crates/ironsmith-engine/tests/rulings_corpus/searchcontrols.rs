//! Exercise search permissions, who makes each choice, and which library
//! actually shuffled. Do not use a changed permutation as evidence of a shuffle.
use super::*;
use ironsmith::{
    AbilityKind, ColorSet, DecisionMaker, Effect, LegalAction, ManaCost, PlayerFilter, StackEntry,
    Subtype, Supertype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, ViewCardsContext,
    },
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    ids::StableId,
    static_abilities::StaticAbilityId,
    triggers::Trigger,
};
const F: Zone = Zone::Battlefield;
const L: Zone = Zone::Library;
const H: Zone = Zone::Hand;
const G: Zone = Zone::Graveyard;
const X: Zone = Zone::Exile;
const C: PlayerId = PlayerId(2);
#[derive(Default)]
struct Pick {
    decline: bool,
    remaining: usize,
    preferred: Option<ObjectId>,
    replacement: Option<ObjectId>,
    choosers: Vec<PlayerId>,
    public: usize,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(agent) = self.replacement {
            if c.description.contains("replacement effect") {
                assert_eq!(g.controlling_player_for(c.player), A);
                return vec![
                    c.options
                        .iter()
                        .find(|o| o.legal && o.object_id == Some(agent))
                        .unwrap()
                        .index,
                ];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut legal = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect::<Vec<_>>();
        if !c.private_search && !legal.iter().any(|&x| g.object(x).unwrap().zone == L) {
            return First.decide_objects(g, c);
        }
        self.choosers.push(g.controlling_player_for(c.player));
        legal.sort_by_key(|&i| Some(i) != self.preferred);
        let required = if c.allow_partial_completion { 0 } else { c.min };
        let n = self
            .remaining
            .max(required)
            .min(c.max.unwrap_or(usize::MAX))
            .min(legal.len());
        self.remaining = self.remaining.saturating_sub(n);
        legal.truncate(n);
        legal
    }
    fn view_cards(&mut self, _: &GameState, _: PlayerId, ids: &[ObjectId], c: &ViewCardsContext) {
        if c.public {
            self.public += ids.len()
        }
    }
}
fn pick(n: usize) -> Pick {
    Pick {
        remaining: n,
        ..Default::default()
    }
}
fn fixture(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn piece(name: &str, t: CardType) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(2, 2))
}
fn basic(t: Subtype) -> CardDefinition {
    piece(&format!("{t:?}"), CardType::Land)
        .supertypes(vec![Supertype::Basic])
        .subtypes(vec![t])
        .build()
}
fn land(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    g.create_object_from_definition(&basic(t), p, L)
}
fn id(g: &GameState, x: ObjectId) -> StableId {
    g.object(x).unwrap().stable_id
}
fn at(g: &GameState, s: StableId, z: Zone) -> ObjectId {
    let i = g.find_object_by_stable_id(s).unwrap();
    assert_eq!(g.object(i).unwrap().zone, z);
    i
}
fn searched(g: &GameState, p: PlayerId) -> bool {
    g.turn_store
        .turn_history
        .player_searched_library_this_turn(p)
}
fn watch(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = piece("Observer", CardType::Enchantment)
        .with_trigger(
            Trigger::player_shuffles_library(PlayerFilter::Specific(p), false, false),
            vec![Effect::gain_life(1)],
        )
        .build();
    g.create_object_from_definition(&d, A, F)
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn shuffled(g: &mut GameState, w: ObjectId, n: usize) {
    assert_eq!(
        drain(g).entries.iter().filter(|e| e.source == w).count(),
        n,
        "shuffle observer"
    );
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let src = g.create_object_from_definition(d, p, Zone::Stack);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        p,
        Some(src),
        None,
    );
    let mut e = StackEntry::new(src, p);
    e.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e);
    src
}
fn push(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    if c.id == 63445 {
        return cast(g, &c.faces[1], A, ts);
    }
    if matches!(
        c.id,
        3105 | 5465
            | 9029
            | 11718
            | 12795
            | 12796
            | 14515
            | 15639
            | 17899
            | 19866
            | 20379
            | 23717
            | 23964
            | 26796
            | 28337
            | 34757
            | 37252
            | 38260
            | 45516
            | 45517
            | 45531
            | 48494
            | 49002
            | 50707
            | 52472
            | 58213
            | 72978
    ) {
        let src = cast(g, &c.def, A, ts);
        if c.id == 23717 {
            g.stack.last_mut().unwrap().x_value = Some(10);
            g.object_mut(src).unwrap().x_value = Some(10);
        }
        return src;
    }
    let src = g.create_object_from_definition(&c.def, A, F);
    if matches!(c.id, 346 | 3369 | 7931 | 7932) {
        g.move_object_by_effect(src, G).unwrap();
        let mut q = drain(g);
        q.entries.retain(|e| e.source == src);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
        return src;
    }
    let mut entries = c
        .def
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(a) => Some((i, a.effects.clone())),
            AbilityKind::Triggered(a) => Some((i, a.effects.clone())),
            _ => None,
        });
    let (i, program) = match c.id {
        44162 | 67533 => entries.next_back(),
        66694 => entries.nth(1),
        _ => entries.next(),
    }
    .unwrap();
    g.push_to_stack(
        StackEntry::ability(src, A, program)
            .with_ability_index(i)
            .with_targets(ts),
    );
    if matches!(c.id, 13895 | 26140 | 28867 | 35214 | 44162 | 64366 | 69891) {
        g.move_object_by_effect(src, if matches!(c.id, 13895 | 64366) { X } else { G })
            .unwrap();
    }
    src
}
fn agent(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.phase = Phase::FirstMain;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    if c.id == 46974 {
        g.create_object_from_definition(&c.def, C, F);
    }
    let latest = g.create_object_from_definition(&c.def, A, F);
    let d = if c.id == 46982 {
        fixture("harrow", "Harrow")
    } else {
        basic(Subtype::Forest)
    };
    let prize = g.create_object_from_definition(&d, B, L);
    let key = id(&g, prize);
    land(&mut g, B, Subtype::Island);
    let mut other = None;
    let tutor = if c.id == 46973 {
        let second = g.create_object_from_definition(
            &piece("Brambleweft Behemoth", CardType::Creature).build(),
            B,
            G,
        );
        other = Some(id(&g, second));
        fixture("nissa-s-encouragement", "Nissa's Encouragement")
    } else {
        fixture("demonic-tutor", "Demonic Tutor")
    };
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.controlling_player_for(B), B);
    cast(&mut g, &tutor, B, vec![]);
    let mut dm = Pick {
        preferred: Some(prize),
        replacement: (c.id == 46974).then_some(latest),
        ..pick(3)
    };
    resolve(&mut g, &mut dm);
    assert_eq!(g.controlling_player_for(B), B);
    assert!(
        !dm.choosers.is_empty() && dm.choosers.iter().all(|&p| p == A),
        "search controllers {:?}",
        dm.choosers
    );
    let found = at(&g, key, X);
    assert!(g.player(B).unwrap().hand.is_empty());
    if let Some(s) = other {
        at(&g, s, X);
    }
    if c.id == 46976 {
        g.mark_player_lost(B).unwrap();
        assert!(!g.exile.contains(&found));
        return;
    }
    if c.id == 46982 {
        let offered = |g: &GameState| {
            ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==found))
        };
        assert!(offered(&g).is_none());
        g.player_mut(A).unwrap().mana_pool.red = 3;
        assert!(offered(&g).is_none());
        let cost = g.create_object_from_definition(&basic(Subtype::Mountain), A, F);
        g.tap(cost);
        let action = offered(&g).expect("enough mana and a land to sacrifice");
        super::myriad::act(&mut g, A, action, &mut First).unwrap();
        assert!(!g.battlefield.contains(&cost));
        assert_eq!(g.players[0].mana_pool.total(), 0);
    } else {
        assert!(
            ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .contains(&LegalAction::PlayLand { land_id: found })
        );
    }
}
fn empty(c: &Case) {
    let mut g = game();
    // Resolve Day's Undoing outside its controller's turn. Otherwise
    // ending the turn suppresses the very triggers used as observers.
    if c.id == 15639 {
        g.turn.active_player = B;
    }
    let wa = watch(&mut g, A);
    let wb = watch(&mut g, B);
    for p in [A, B] {
        for _ in 0..9 {
            land(&mut g, p, Subtype::Island);
        }
    }
    let opponent = matches!(c.id, 11718 | 13895 | 38260 | 48494 | 50707);
    push(
        &mut g,
        c,
        if opponent {
            vec![Target::Player(B)]
        } else {
            vec![]
        },
    );
    resolve(&mut g, &mut pick(0));
    let q = drain(&mut g);
    let count = |w| q.entries.iter().filter(|e| e.source == w).count();
    assert_eq!(
        count(wa),
        usize::from(matches!(c.id, 3105 | 15639 | 50707 | 63445))
    );
    assert_eq!(
        count(wb),
        usize::from(matches!(c.id, 11718 | 13895 | 15639 | 38260 | 63445))
    );
    if c.id == 15639 {
        assert_eq!(g.players[1].hand.len(), 7);
    }
    assert_eq!(
        g.players[0].hand.len(),
        match c.id {
            11718 | 13895 | 38260 => 1,
            15639 => 7,
            _ => 0,
        }
    );
    assert_eq!(g.players[0].life, 20);
}
fn observer(c: &Case) {
    for n in [0, 1, 4] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, F);
        for _ in 0..n {
            land(&mut g, B, Subtype::Island);
        }
        let x = g.new_object_id();
        g.push_to_stack(StackEntry::ability(x, B, vec![Effect::shuffle_library()]));
        resolve(&mut g, &mut pick(1));
        let mut q = drain(&mut g);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g, &mut pick(1));
        if c.id == 50724 {
            assert_eq!(g.players[1].life, 18);
        } else {
            assert_eq!(g.counter_count(src, CounterType::PlusOnePlusOne), 1);
        }
    }
}
fn lands(c: &Case) {
    let cap = match c.id {
        7931 | 23410 | 64366 => 0,
        72978 => 2,
        54862 => 3,
        _ => 1,
    };
    for n in 0..=cap {
        let mut g = game();
        let p = if matches!(c.id, 23410 | 54862) { B } else { A };
        let w = watch(&mut g, p);
        if c.id == 7932 {
            for _ in 0..3 {
                g.create_object_from_definition(&basic(Subtype::Island), B, F);
            }
        }
        let count = if c.id == 7932 && n == 1 { 1 } else { 4 };
        let ids = (0..count)
            .map(|_| {
                let x = land(
                    &mut g,
                    p,
                    if matches!(c.id, 7931 | 7932) {
                        Subtype::Plains
                    } else {
                        Subtype::Forest
                    },
                );
                id(&g, x)
            })
            .collect::<Vec<_>>();
        push(
            &mut g,
            c,
            if c.id == 23410 {
                vec![Target::Player(B)]
            } else {
                vec![]
            },
        );
        resolve(&mut g, &mut pick(n));
        assert!(searched(&g, p));
        shuffled(&mut g, w, 1);
        let put = ids
            .iter()
            .filter_map(|&s| g.find_object_by_stable_id(s))
            .filter(|x| g.battlefield.contains(x))
            .collect::<Vec<_>>();
        assert_eq!(put.len(), n);
        assert!(put.iter().all(|&x| g.is_tapped(x)));
        assert_eq!(
            put.iter()
                .filter(|&&x| g.current_controller(x) == Some(A))
                .count(),
            if c.id == 54862 { n.min(1) } else { n }
        );
        assert!(g.player(p).unwrap().hand.is_empty());
    }
}
fn selection(c: &Case) {
    use CardType::*;
    let limit = match c.id {
        9029 | 39723 => 3,
        20379 | 76316 => 1,
        23964 | 12795 => 0,
        _ => 2,
    };
    // This ruling is conditional on actually finding one card. With
    // zero cards there is no chosen card to shuffle back in.
    for n in usize::from(c.id == 20379)..=limit {
        let mut g = game();
        let w = watch(&mut g, A);
        match c.id {
            19866 | 26796 | 26140 | 58213 | 76316 => {
                let list = if c.id == 76316 {
                    vec![Subtype::Forest, Subtype::Plains]
                } else {
                    vec![
                        Subtype::Island,
                        Subtype::Swamp,
                        Subtype::Mountain,
                        Subtype::Plains,
                    ]
                };
                for t in list {
                    land(&mut g, A, t);
                }
            }
            12795 | 12796 | 39722 | 39723 | 20379 => {
                let colors = if c.id == 39722 {
                    vec![ColorSet::BLACK.union(ColorSet::GREEN); 2]
                } else if c.id == 12796 {
                    vec![ColorSet::WHITE.union(ColorSet::BLUE); 2]
                } else {
                    vec![
                        ColorSet::BLACK,
                        ColorSet::GREEN,
                        ColorSet::BLUE,
                        ColorSet::WHITE,
                        ColorSet::RED,
                    ]
                };
                for (i, color) in colors.into_iter().enumerate() {
                    g.create_object_from_definition(
                        &piece(&format!("Color {i}"), Instant)
                            .color_indicator(color)
                            .build(),
                        A,
                        L,
                    );
                }
            }
            _ => {
                for m in [1, 1, 2, 3] {
                    let d = piece("Sample", if c.id == 23964 { Instant } else { Creature })
                        .mana_cost(ManaCost::from_generic(m))
                        .build();
                    g.create_object_from_definition(&d, A, L);
                }
            }
        }
        push(
            &mut g,
            c,
            if c.id == 26796 {
                vec![Target::Player(B)]
            } else {
                vec![]
            },
        );
        resolve(&mut g, &mut pick(n));
        assert!(searched(&g, A));
        shuffled(&mut g, w, 1);
        assert!(g.stack.is_empty());
        if c.id == 20379 {
            assert_eq!(g.exile.len(), 1);
            assert_eq!(g.players[0].library.len(), 5);
            continue;
        }
        if matches!(c.id, 9029 | 19866 | 26796 | 39722 | 39723) {
            // A resolving sorcery also ends up in its owner's graveyard.
            assert_eq!(
                g.players[0].graveyard.len(),
                n + usize::from(matches!(c.id, 9029 | 19866 | 26796))
            );
        } else {
            assert_eq!(g.players[0].hand.len(), n);
        }
    }
}
fn decline(c: &Case) {
    let mut g = game();
    let opponent = matches!(c.id, 7630 | 37252);
    let p = if opponent { B } else { A };
    let w = watch(&mut g, p);
    for i in 0..2 {
        match c.id {
            38968 => {
                land(&mut g, A, Subtype::Swamp);
            }
            45504 => {
                land(&mut g, A, Subtype::Island);
            }
            _ => {
                let ty = match c.id {
                    346 | 75163 => CardType::Enchantment,
                    37252 => CardType::Sorcery,
                    _ => CardType::Creature,
                };
                g.create_object_from_definition(&piece(&format!("Suitable {i}"), ty).build(), p, L);
            }
        }
    }
    let src = if matches!(c.id, 38968 | 45504) {
        let src = g.create_object_from_definition(&c.def, A, F);
        let index = g
            .current_abilities(src)
            .unwrap()
            .iter()
            .position(|a| matches!(&a.kind, AbilityKind::Activated(_)))
            .unwrap();
        let action = LegalAction::ActivateAbility {
            source: src,
            ability_index: index,
        };
        assert!(
            ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .contains(&action)
        );
        super::myriad::act(&mut g, A, action, &mut First).unwrap();
        src
    } else {
        push(
            &mut g,
            c,
            if c.id == 37252 {
                vec![Target::Player(B)]
            } else {
                vec![]
            },
        )
    };
    let skip = matches!(c.id, 7630 | 9104);
    let mut dm = Pick {
        decline: skip,
        ..pick(0)
    };
    resolve(&mut g, &mut dm);
    assert_eq!(searched(&g, if c.id == 37252 { A } else { p }), !skip);
    shuffled(&mut g, w, usize::from(!skip));
    assert_eq!(g.player(p).unwrap().library.len(), 2);
    assert_eq!(dm.public, 0);
    assert!(g.stack.is_empty());
    if c.id == 346 {
        assert!(!g.battlefield.contains(&src));
        assert_eq!(g.exile.len(), 1);
    }
}
fn required(c: &Case) {
    for n in [0usize, 1, 2, 4, 7] {
        if c.id == 17899 && n < 5 {
            continue;
        }
        let mut g = game();
        let p = if matches!(c.id, 17899 | 66694) { A } else { B };
        let w = watch(&mut g, p);
        for _ in 0..n {
            land(&mut g, p, Subtype::Forest);
        }
        push(
            &mut g,
            c,
            if p == B {
                vec![Target::Player(B)]
            } else {
                vec![]
            },
        );
        resolve(&mut g, &mut pick(0));
        assert!(searched(&g, A));
        if c.id == 17899 {
            assert_eq!(g.players[0].library.len(), 5);
            assert_eq!(g.exile.len(), 2);
            assert_eq!(g.players[0].life, 10);
        } else {
            shuffled(&mut g, w, 1);
            if c.id == 66694 {
                assert_eq!(g.players[0].life, 17);
                assert_eq!(g.players[0].hand.len(), n.min(1));
            } else {
                assert_eq!(g.exile.len(), n.min(if c.id == 35214 { 3 } else { 1 }));
            }
        }
    }
}
fn named(c: &Case) {
    if matches!(c.id, 45516 | 45517) {
        for n in 0..=3 {
            let mut g = game();
            let wrong = g.create_object_from_definition(
                &fixture("sheltered-thicket", "Sheltered Thicket"),
                A,
                L,
            );
            land(&mut g, A, Subtype::Forest);
            for name in ["Brambleweft Behemoth", "Nissa, Genesis Mage"] {
                g.create_object_from_definition(&piece(name, CardType::Creature).build(), A, L);
            }
            push(&mut g, c, vec![]);
            resolve(&mut g, &mut pick(n));
            assert_eq!(g.players[0].hand.len(), n);
            assert!(g.players[0].library.contains(&wrong));
        }
    } else if c.id == 7556 {
        let mut g = game();
        let ids = [
            ("festering-newt", "Festering Newt"),
            ("bubbling-cauldron", "Bubbling Cauldron"),
        ]
        .map(|(r, n)| g.create_object_from_definition(&fixture(r, n), A, L));
        push(&mut g, c, vec![]);
        for x in ids {
            let mut h = g.clone();
            let s = id(&g, x);
            resolve(
                &mut h,
                &mut Pick {
                    preferred: Some(x),
                    ..pick(1)
                },
            );
            let i = at(&h, s, F);
            assert!(h.is_tapped(i));
        }
    } else {
        let name = match c.id {
            28337 => "Jace, Ingenious Mind-Mage",
            34757 => "Jace, Arcane Strategist",
            _ => "Basri, Devoted Paladin",
        };
        for invalid in [false, true] {
            let mut g = game();
            let x =
                g.create_object_from_definition(&piece(name, CardType::Planeswalker).build(), A, L);
            let s = id(&g, x);
            let hit = creature(&mut g, "Fleeting", 2, 2);
            push(
                &mut g,
                c,
                if invalid {
                    vec![Target::Object(hit)]
                } else {
                    vec![]
                },
            );
            g.move_object_by_effect(hit, X).unwrap();
            resolve(&mut g, &mut pick(1));
            assert_eq!(searched(&g, A), !invalid);
            at(&g, s, if invalid { L } else { H });
        }
    }
}
fn other(c: &Case) {
    let mut g = game();
    match c.id {
        3369 => {
            let x = g.create_object_from_definition(
                &piece("Walker", CardType::Planeswalker).loyalty(3).build(),
                A,
                L,
            );
            push(&mut g, c, vec![]);
            let gone = *g.players[0].graveyard.last().unwrap();
            g.move_object_by_effect(gone, X).unwrap();
            resolve(&mut g, &mut pick(1));
            assert!(!searched(&g, A));
            assert!(g.players[0].library.contains(&x));
        }
        23717 => {
            let x = creature(&mut g, "Runner", 1, 1);
            land(&mut g, A, Subtype::Forest);
            push(&mut g, c, vec![]);
            resolve(&mut g, &mut pick(0));
            assert_eq!(g.current_power(x), Some(11));
            assert_eq!(g.current_toughness(x), Some(11));
            assert!(g.current_has_static_ability_id(x, StaticAbilityId::Haste));
        }
        _ => {
            let w = watch(&mut g, B);
            for t in [
                CardType::Instant,
                CardType::Creature,
                CardType::Land,
                CardType::Artifact,
            ] {
                g.create_object_from_definition(&piece("Delirium", t).build(), A, G);
            }
            g.create_object_from_definition(&basic(Subtype::Island), B, H);
            land(&mut g, B, Subtype::Forest);
            push(&mut g, c, vec![Target::Player(B)]);
            resolve(&mut g, &mut pick(0));
            assert_eq!(searched(&g, A), c.id == 49002);
            assert!(g.exile.is_empty());
            // Reap Intellect ends with an unconditional shuffle, even
            // when the preceding per-card search loop has zero iterations.
            shuffled(&mut g, w, usize::from(matches!(c.id, 49002 | 52472)));
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "agent" => agent(c),
        "empty" => empty(c),
        "observer" => observer(c),
        "lands" => lands(c),
        "selection" => selection(c),
        "decline" => decline(c),
        "mandatory" => required(c),
        "named" => named(c),
        "other" => other(c),
        _ => unreachable!(),
    }
}
