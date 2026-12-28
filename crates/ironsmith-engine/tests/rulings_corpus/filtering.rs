//! Probe specific library positions, card identities and the options shown to
//! the resolving player. The end of the library sequence is the top.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ColorSet, CombatState, DecisionMaker, Effect,
    ManaCost, StackEntry, Step, Subtype, Target, TriggerEvent, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, OrderContext, PartitionContext, SelectObjectsContext, SelectOptionsContext,
        TextInputContext, ViewCardsContext,
    },
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        apply_attacker_declarations_with_dm, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    ids::StableId,
    object::AttachmentTarget,
};
const H: Zone = Zone::Hand;
const G: Zone = Zone::Graveyard;
const F: Zone = Zone::Battlefield;
const L: Zone = Zone::Library;
const X: Zone = Zone::Exile;
#[derive(Default)]
struct Choose {
    yes: bool,
    all: bool,
    reverse: bool,
    answers: Vec<bool>,
    prefer: Vec<StableId>,
    seen: Vec<ObjectId>,
    orders: Vec<Vec<ObjectId>>,
}
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        if !c.can_accept {
            return false;
        }
        if !self.answers.is_empty() {
            self.answers.remove(0)
        } else {
            self.yes
        }
    }
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        "Forest".into()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.yes && c.min == 0 {
            return vec![];
        }
        First.decide_options(g, c)
    }
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        if self.yes {
            c.cards.iter().map(|x| x.0).collect()
        } else {
            vec![]
        }
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c.items.iter().map(|x| x.0).collect();
        if self.reverse {
            v.reverse();
        }
        self.orders.push(v.clone());
        v
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        v.sort_by_key(|&i| {
            self.prefer
                .iter()
                .position(|&s| s == key(g, i))
                .unwrap_or(usize::MAX)
        });
        v.truncate(
            c.min
                .max(if self.all {
                    v.len()
                } else {
                    usize::from(self.yes)
                })
                .min(c.max.unwrap_or(usize::MAX)),
        );
        v
    }
    fn view_cards(&mut self, _: &GameState, _: PlayerId, ids: &[ObjectId], _: &ViewCardsContext) {
        self.seen.extend(ids);
    }
}
fn pick(yes: bool) -> Choose {
    Choose {
        yes,
        ..Default::default()
    }
}
fn key(g: &GameState, i: ObjectId) -> StableId {
    g.object(i).unwrap().stable_id
}
fn now(g: &GameState, s: StableId) -> ObjectId {
    g.find_object_by_stable_id(s).unwrap()
}
fn zone(g: &GameState, s: StableId) -> Zone {
    g.object(now(g, s)).unwrap().zone
}
fn filler(t: CardType) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(
        CardId::new(),
        if t == CardType::Land {
            "Forest"
        } else {
            "Sample"
        },
    )
    .card_types(vec![t])
    .mana_cost(ManaCost::from_generic(2))
    .power_toughness(PowerToughness::fixed(2, 3))
}
fn make(g: &mut GameState, p: PlayerId, z: Zone, t: CardType) -> ObjectId {
    g.create_object_from_definition(&filler(t).build(), p, z)
}
fn seed(g: &mut GameState, p: PlayerId, n: usize) -> Vec<ObjectId> {
    (0..n).map(|_| make(g, p, L, CardType::Instant)).collect()
}
fn lib(g: &GameState, p: PlayerId) -> Vec<ObjectId> {
    g.player(p).unwrap().library.iter().copied().collect()
}
fn resolve(g: &mut GameState, dm: &mut Choose) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    let d = if matches!(c.id, 52536 | 74109) {
        &c.faces[1]
    } else {
        &c.def
    };
    let s = g.create_object_from_definition(d, A, Zone::Stack);
    let mut e = StackEntry::new(s, A).with_targets(ts);
    if c.id == 33459 {
        e = e.with_chosen_modes(Some(vec![1]));
    }
    if matches!(c.id, 2486 | 14495 | 71332) {
        g.object_mut(s).unwrap().x_value = Some(3);
        e = e.with_x(3);
    }
    g.push_to_stack(e);
    s
}
fn enter(g: &mut GameState, c: &Case) -> ObjectId {
    let s = g.create_object_from_definition(
        &c.def,
        A,
        if matches!(c.id, 7863 | 20839 | 69646) {
            G
        } else {
            F
        },
    );
    g.refresh_continuous_state().unwrap();
    s
}
fn push(g: &mut GameState, c: &Case, s: ObjectId, ts: Vec<Target>, n: usize) {
    let act = matches!(
        c.id,
        7863 | 7916
            | 58292
            | 34832
            | 17625
            | 17626
            | 18758
            | 36522
            | 45557
            | 73431
            | 49879
            | 57613
            | 57614
    );
    let (i, program) = c
        .def
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(v) if !act => Some((i, v.effects.clone())),
            AbilityKind::Activated(v) if act => Some((i, v.effects.clone())),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let mut e = StackEntry::ability(s, A, program)
        .with_ability_index(i)
        .with_targets(ts);
    if c.id == 67137 {
        e = e.with_x(3);
    }
    g.push_to_stack(e);
}
fn ability(g: &mut GameState, c: &Case) -> ObjectId {
    let s = enter(g, c);
    push(g, c, s, vec![], usize::from(matches!(c.id, 45557 | 57613)));
    s
}
fn queued(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn small(c: &Case) {
    for n in [0usize, 1, 2, 4] {
        let mut g = game();
        let p = if matches!(c.id, 7863 | 7916 | 20839 | 39498) {
            A
        } else {
            B
        };
        let v = seed(&mut g, p, n);
        let mut depth = 2;
        let s = match c.id {
            7863 | 7916 => ability(&mut g, c),
            20839 => {
                let x = g.create_object_from_definition(&c.def, A, F);
                let id = g.move_object_by_effect(x, G).unwrap();
                queued(&mut g);
                assert_eq!(g.stack.len(), 1);
                id
            }
            39498 => {
                let i = make(&mut g, A, L, CardType::Creature);
                spell(&mut g, c, vec![]);
                i
            }
            39662 => {
                let i = make(&mut g, B, H, CardType::Creature);
                spell(&mut g, c, vec![Target::Player(B)]);
                i
            }
            51162 | 51164 => {
                let i = make(&mut g, B, F, CardType::Creature);
                let src = enter(&mut g, c);
                push(&mut g, c, src, vec![Target::Object(i)], 0);
                depth = if c.id == 51164 && n == 4 { 0 } else { 3 };
                for _ in 0..depth {
                    g.create_object_from_definition(
                        &filler(CardType::Land)
                            .subtypes(vec![Subtype::Plains])
                            .build(),
                        A,
                        F,
                    );
                }
                i
            }
            58292 => {
                let i = make(&mut g, B, F, CardType::Creature);
                let src = enter(&mut g, c);
                assert!(g.attach_object_to_target(src, AttachmentTarget::Object(i)));
                push(&mut g, c, src, vec![], 0);
                i
            }
            _ => {
                let i = make(&mut g, B, F, CardType::Creature);
                spell(&mut g, c, vec![Target::Object(i)]);
                depth = if c.id == 71332 { 3 } else { 1 };
                i
            }
        };
        let id = key(&g, s);
        let mut dm = pick(true);
        dm.prefer.push(id);
        resolve(&mut g, &mut dm);
        let mut after = lib(&g, p);
        assert_eq!(after.len(), n + 1);
        assert_eq!(key(&g, after.remove(n.saturating_sub(depth))), id);
        if c.id != 39498 {
            assert_eq!(after, v);
        }
    }
}
fn top(c: &Case) {
    for put in [false, true] {
        let mut g = game();
        let v = seed(&mut g, A, 4);
        let id = key(&g, v[3]);
        if c.id == 19326 {
            let target = make(&mut g, B, F, CardType::Creature);
            spell(&mut g, c, vec![Target::Object(target)]);
        } else {
            ability(&mut g, c);
        }
        let mut dm = pick(put);
        if matches!(c.id, 10467 | 34832) {
            dm.prefer.push(key(&g, v[2]));
        }
        resolve(&mut g, &mut dm);
        if matches!(c.id, 10467 | 34832) {
            assert_eq!(lib(&g, A), vec![v[0], v[1], v[3]]);
            assert_eq!(g.players[0].graveyard.len(), 1);
        } else {
            assert_eq!(zone(&g, id), if put { G } else { L });
            assert_eq!(lib(&g, A), v[..4 - usize::from(put)]);
        }
    }
}

fn look(c: &Case) {
    for t in [CardType::Land, CardType::Instant, CardType::Creature] {
        let mut g = game();
        let mut v = seed(&mut g, A, 3);
        let i = make(&mut g, A, L, t);
        let id = key(&g, i);
        v.push(i);
        let mut dm = pick(false);
        if c.id == 23173 {
            let x = g.create_object_from_definition(&c.def, A, H);
            g.move_object_by_effect(x, F).unwrap();
            queued(&mut g);
            assert_eq!(g.stack.len(), 1);
        } else if c.id == 52536 {
            spell(&mut g, c, vec![]);
        } else {
            ability(&mut g, c);
        }
        let expected = match c.id {
            16001 => {
                dm.answers = if t == CardType::Creature {
                    vec![false, true]
                } else {
                    vec![true]
                };
                vec![i, v[0], v[1], v[2]]
            }
            17625 | 17626 if t == CardType::Land => {
                resolve(&mut g, &mut dm);
                assert_eq!(zone(&g, id), H);
                assert_eq!(g.players[0].hand.len(), 3);
                assert!(g.battlefield.is_empty());
                continue;
            }
            18758 if t == CardType::Land => {
                resolve(&mut g, &mut dm);
                assert_eq!(zone(&g, id), F);
                continue;
            }
            23173 | 52536 => {
                let mut accept = g.clone();
                resolve(&mut g, &mut dm);
                assert_eq!(zone(&g, id), H, "declined optional battlefield placement of {t:?}");
                if c.id == 23173 && t == CardType::Land {
                    resolve(&mut accept, &mut pick(true));
                    assert_eq!(zone(&accept,id),F);
                    assert!(accept.is_tapped(now(&accept,id)));
                }
                continue;
            }
            36472 if t == CardType::Creature => {
                resolve(&mut g, &mut dm);
                assert_eq!(zone(&g, id), H);
                continue;
            }
            36729 if t == CardType::Creature => {
                resolve(&mut g, &mut dm);
                assert_eq!(zone(&g, id), F);
                continue;
            }
            73431 => vec![i, v[0], v[1], v[2]],
            _ => v,
        };
        resolve(&mut g, &mut dm);
        assert_eq!(lib(&g, A), expected);
    }
}
fn dig(c: &Case) {
    let mut g = game();
    match c.id {
        18819 | 18821 => {
            let mut v = seed(&mut g, A, 11);
            v.push(make(&mut g, A, L, CardType::Creature));
            spell(&mut g, c, vec![Target::Player(B)]);
            let r = g.random_seed();
            resolve(&mut g, &mut pick(false));
            assert_ne!(r, g.random_seed());
            assert_eq!(lib(&g, A).len(), v.len());
            assert!(v.iter().all(|i| g.players[0].library.contains(i)));
            assert!(g.exile.is_empty());
        }
        29396 => {
            for keep in [false, true] {
                let mut g = game();
                seed(&mut g, A, 2);
                let attacker = creature(&mut g, "Raider", 1, 1);
                g.mark_creature_attacked_this_turn(attacker);
                ability(&mut g, c);
                resolve(&mut g, &mut pick(keep));
                assert_eq!(lib(&g, A).len(), usize::from(keep));
                assert_eq!(g.players[0].graveyard.len(), 2 - usize::from(keep));
            }
        }
        39451 => {
            let v = seed(&mut g, A, 6);
            let s = enter(&mut g, c);
            let event = TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    s,
                    DamageTarget::Player(B),
                    4,
                    true,
                    EventCause::combat_damage(s),
                ),
                Default::default(),
            );
            let mut q = TriggerQueue::new();
            for tr in ironsmith::check_triggers(&g, &event) {
                q.add(tr);
            }
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            resolve(&mut g, &mut pick(false));
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(&lib(&g, A)[3..], &v[..2]);
        }
        45588 => {
            seed(&mut g, A, 6);
            let mut ids = vec![];
            let wu = ColorSet::WHITE.union(ColorSet::BLUE);
            for color in [wu, wu, ColorSet::RED.union(ColorSet::BLUE), ColorSet::RED] {
                let i = g.create_object_from_definition(
                    &filler(CardType::Instant).color_indicator(color).build(),
                    A,
                    L,
                );
                ids.push(key(&g, i));
            }
            ability(&mut g, c);
            resolve(&mut g, &mut pick(false));
            assert_eq!(g.players[0].hand.len(), 2);
            assert_eq!(zone(&g, ids[2]), H);
            assert_eq!(zone(&g, ids[3]), L);
        }
        51417 => {
            for different in [false, true] {
                let mut g = game();
                let v = seed(&mut g, A, 5);
                let ty = if different {
                    Subtype::Goblin
                } else {
                    Subtype::Wizard
                };
                let i = g.create_object_from_definition(
                    &filler(CardType::Creature).subtypes(vec![ty]).build(),
                    A,
                    L,
                );
                let id = key(&g, i);
                let s = g.create_object_from_definition(&c.def, A, H);
                g.move_object_by_effect(s, F).unwrap();
                queued(&mut g);
                resolve(&mut g, &mut pick(true));
                assert_eq!(zone(&g, id), if different { H } else { L });
                assert_eq!(lib(&g, A).last(), Some(&v[1]));
            }
        }
        _ => {
            let count = match c.id {
                56054 => 6,
                72483 => 7,
                _ => 3,
            };
            let mut v = seed(&mut g, A, 2);
            if c.id == 56054 {
                v.push(
                    g.create_object_from_definition(
                        &filler(CardType::Creature)
                            .card_types(vec![CardType::Artifact, CardType::Creature])
                            .build(),
                        A,
                        L,
                    ),
                );
            } else {
                v.push(make(&mut g, A, L, CardType::Instant));
            }
            for _ in 1..count {
                v.push(make(&mut g, A, L, CardType::Land));
            }
            let ids: Vec<_> = v.iter().map(|&i| key(&g, i)).collect();
            ability(&mut g, c);
            let rng = g.random_seed();
            resolve(&mut g, &mut pick(false));
            assert_ne!(rng, g.random_seed());
            assert_eq!(&lib(&g, A)[count..], &v[..2]);
            for s in ids {
                assert_eq!(zone(&g, s), L);
            }
            assert!(g.stack.is_empty());
        }
    }
}
fn returned(c: &Case) {
    for choose in [false, true] {
        let mut g = game();
        let v = seed(&mut g, A, 7);
        let old = make(&mut g, A, H, CardType::Land);
        let fresh = key(&g, v[6]);
        let prior = key(&g, old);
        if c.id == 31022 {
            ability(&mut g, c);
        } else if c.id == 23870 {
            let target = creature(&mut g, "Target", 4, 6);
            spell(&mut g, c, vec![Target::Object(target)]);
        } else {
            spell(&mut g, c, vec![]);
        }
        let another = make(&mut g, A, H, CardType::Instant);
        let mut dm = pick(choose);
        dm.all = choose;
        dm.prefer = vec![prior, if choose { fresh } else { key(&g, another) }];
        resolve(&mut g, &mut dm);
        if matches!(c.id, 8201 | 31022) {
            let lib = lib(&g, A);
            let last: Vec<_> = lib.iter().rev().take(2).map(|&i| key(&g, i)).collect();
            assert!(dm.prefer.iter().all(|id| last.contains(id)));
            assert_eq!(g.players[0].hand.len(), if c.id == 8201 { 4 } else { 3 });
        } else {
            let fire = c.id == 23870;
            let n = if !choose {
                0
            } else if fire {
                1
            } else {
                2
            };
            let drawn = if fire { n } else { n + 1 };
            assert_eq!(
                g.turn_store.turn_history.cards_drawn_by_player(A) as usize,
                drawn
            );
            assert_eq!(g.players[0].hand.len(), 2 + drawn - n);
            if choose {
                assert!(lib(&g, A)[..n].contains(&now(&g, prior)));
            }
        }
    }
}
fn lift(c: &Case) {
    if c.id == 45922 {
        let mut g = game();
        seed(&mut g, A, 3);
        let s = ability(&mut g, c);
        let id = key(&g, s);
        resolve(&mut g, &mut pick(false));
        assert_eq!(lib(&g, A).last(), Some(&now(&g, id)));
        return;
    }
    let mut g = game();
    let original = seed(&mut g, A, 3);
    let t = if c.id == 25052 {
        CardType::Artifact
    } else {
        CardType::Creature
    };
    let x = make(&mut g, A, G, t);
    let y = make(&mut g, A, G, t);
    let a = key(&g, x);
    let b = key(&g, y);
    spell(&mut g, c, vec![Target::Object(x), Target::Object(y)]);
    let mut outcomes = vec![];
    for reverse in [false, true] {
        let mut h = g.clone();
        let mut dm = pick(true);
        dm.reverse = reverse;
        dm.prefer = if reverse { vec![b, a] } else { vec![a, b] };
        resolve(&mut h, &mut dm);
        assert_eq!(h.players[0].hand.len(), 1);
        assert_eq!(lib(&h, A).len(), 4);
        assert_eq!(&lib(&h, A)[..3], original);
        let s = key(&h, h.players[0].hand[0]);
        assert!(s == a || s == b);
        outcomes.push(s);
    }
    assert_ne!(
        outcomes[0], outcomes[1],
        "changing order should change the drawn card"
    );
}

fn mill(c: &Case) {
    let mut g = game();
    match c.id {
        2486 => {
            let v = seed(&mut g, A, 5);
            let i = make(&mut g, A, L, CardType::Land);
            let s = key(&g, i);
            let r = g.random_seed();
            spell(&mut g, c, vec![]);
            resolve(&mut g, &mut pick(true));
            assert_ne!(r, g.random_seed());
            assert_eq!(zone(&g, s), F);
            assert!(g.is_tapped(now(&g, s)));
            assert_eq!(&lib(&g, A)[2..], &v[..3]);
        }
        14495 => {
            let v = seed(&mut g, A, 3);
            let mut ids = vec![];
            for color in [ColorSet::RED, ColorSet::RED, ColorSet::BLUE] {
                let i = g.create_object_from_definition(
                    &filler(CardType::Instant).color_indicator(color).build(),
                    A,
                    L,
                );
                assert_eq!(g.current_colors(i), Some(color));
                ids.push(key(&g, i));
            }
            let fourth = key(&g, v[2]);
            spell(&mut g, c, vec![]);
            resolve(&mut g, &mut pick(true));
            for id in ids {
                assert_eq!(zone(&g, id), X);
            }
            assert_eq!(zone(&g, fourth), H);
            assert_eq!(g.players[1].life, 18);
        }
        32764 => {
            for z in [G, H] {
                let mut g = game();
                let v = seed(&mut g, B, 6);
                let i = g.create_object_from_definition(&c.def, A, z);
                struct Mill;
                impl DecisionMaker for Mill {
                    fn decide_targets(
                        &mut self,
                        _: &GameState,
                        _: &ironsmith::decisions::context::TargetsContext,
                    ) -> Vec<Target> {
                        vec![Target::Player(B)]
                    }
                    fn decide_number(
                        &mut self,
                        _: &GameState,
                        c: &ironsmith::decisions::context::NumberContext,
                    ) -> u32 {
                        if c.is_x_value { 2 } else { c.max }
                    }
                }
                super::myriad::fund(&mut g, "2u");
                let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,ironsmith::LegalAction::CastSpell{spell_id,..} if *spell_id==i)).unwrap();
                super::myriad::act(&mut g, A, a, &mut Mill).unwrap();
                assert_eq!(g.stack[0].x_value, Some(2));
                assert_eq!(g.stack[0].targets, [Target::Player(B)]);
                resolve(&mut g, &mut pick(true));
                let n = if z == G { 4 } else { 2 };
                assert_eq!(lib(&g, B), v[..6 - n]);
                assert_eq!(g.players[1].graveyard.len(), n);
            }
        }
        51908 => {
            for n in [2, 3] {
                let mut g = game();
                seed(&mut g, A, n);
                let s = enter(&mut g, c);
                let event = TriggerEvent::new_with_provenance(
                    DamageEvent::with_cause(
                        s,
                        DamageTarget::Player(B),
                        3,
                        true,
                        EventCause::combat_damage(s),
                    ),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                for tr in ironsmith::check_triggers(&g, &event) {
                    q.add(tr);
                }
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                resolve(&mut g, &mut pick(true));
                assert_eq!(g.players[0].graveyard.len(), if n == 3 { 3 } else { 0 });
            }
        }
        66057 => {
            for n in [3usize, 11] {
                let mut g = game();
                seed(&mut g, B, n);
                let mut ds = vec![];
                for _ in 0..2 {
                    let i = enter(&mut g, c);
                    g.remove_summoning_sickness(i);
                    ds.push(AttackerDeclaration {
                        creature: i,
                        target: AttackTarget::Player(B),
                    });
                }
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                g.refresh_continuous_state().unwrap();
                let mut combat = CombatState::default();
                let mut q = TriggerQueue::new();
                apply_attacker_declarations_with_dm(&mut g, &mut combat, &mut q, &ds, &mut First)
                    .unwrap();
                g.combat = Some(combat);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.len(), 2);
                for left in [n / 2, n / 4] {
                    resolve(&mut g, &mut pick(true));
                    assert_eq!(lib(&g, B).len(), left);
                }
            }
        }
        67137 => {
            let v = seed(&mut g, A, 8);
            let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let identity = key(&g, spell);
            g.object_mut(spell).unwrap().x_value = Some(3);
            g.push_to_stack(StackEntry::new(spell, A).with_x(3));
            resolve(&mut g, &mut pick(true));
            let s = now(&g, identity);
            queued(&mut g);
            assert_eq!(g.stack.len(), 1);
            g.move_object_by_effect(s, X).unwrap();
            resolve(&mut g, &mut pick(true));
            assert_eq!(lib(&g, A), v[..2]);
            assert_eq!(g.players[0].graveyard.len(), 6);
        }
        _ => unreachable!(),
    }
}
fn single(c: &Case) {
    let mut g = game();
    let v = seed(&mut g, A, 6);
    let old = key(&g, v[5]);
    match c.id {
        45532 => {
            for power in [None, Some(0), Some(2)] {
                let mut h = g.clone();
                if let Some(p) = power {
                    h.create_object_from_definition(
                        &filler(CardType::Creature)
                            .power_toughness(PowerToughness::fixed(p, 3))
                            .build(),
                        A,
                        L,
                    );
                }
                let s = key(&h, *lib(&h, A).last().unwrap());
                spell(&mut h, c, vec![]);
                resolve(&mut h, &mut pick(false));
                assert_eq!(h.players[0].hand.len(), power.unwrap_or(0) as usize);
                assert_eq!(zone(&h, s), if power == Some(2) { H } else { L });
            }
        }
        48595 => {
            let s = spell(&mut g, c, vec![]);
            let id = key(&g, s);
            resolve(&mut g, &mut pick(true));
            assert_eq!(zone(&g, id), H);
            assert!(g.players[0].graveyard.is_empty());
            assert_eq!(&lib(&g, A)[3..], &v[..3]);
        }
        49646 => {
            let mut moved = false;
            for _ in 0..12 {
                let r = g.random_seed();
                let before = lib(&g, A);
                let upper: Vec<_> = before.iter().rev().take(3).map(|&i| key(&g, i)).collect();
                spell(&mut g, c, vec![]);
                resolve(&mut g, &mut pick(true));
                assert_ne!(g.random_seed(), r);
                moved |= lib(&g, A)
                    .iter()
                    .take(3)
                    .any(|&i| upper.contains(&key(&g, i)));
                seed(&mut g, A, 1);
            }
            assert!(moved, "cards looked at must participate in the shuffle");
        }
        49879 => {
            ability(&mut g, c);
            let i = make(&mut g, A, L, CardType::Land);
            let id = key(&g, i);
            resolve(&mut g, &mut pick(true));
            assert_eq!(zone(&g, id), X);
            assert_eq!(lib(&g, A), v);
        }
        50713 => {
            seed(&mut g, B, 7);
            let s = enter(&mut g, c);
            g.push_to_stack(StackEntry::ability(s, B, vec![Effect::shuffle_library()]));
            resolve(&mut g, &mut pick(true));
            queued(&mut g);
            let card = make(&mut g, B, L, CardType::Creature);
            let id = key(&g, card);
            let mut dm = pick(true);
            dm.prefer.push(id);
            resolve(&mut g, &mut dm);
            assert_eq!(zone(&g, id), X);
        }
        57613 => {
            let s = ability(&mut g, c);
            let id = key(&g, s);
            g.move_object_by_effect(s, X).unwrap();
            resolve(&mut g, &mut pick(true));
            assert_eq!(zone(&g, id), X);
            assert_eq!(zone(&g, old), H);
            assert_eq!(lib(&g, A), v[..5]);
        }
        57614 => {
            let s = ability(&mut g, c);
            let id = key(&g, s);
            push(&mut g, c, s, vec![], 1);
            resolve(&mut g, &mut pick(true));
            assert_eq!(zone(&g, old), H);
            let top = now(&g, id);
            assert_eq!(lib(&g, A).last(), Some(&top));
            let mut dm = pick(true);
            dm.reverse = true;
            resolve(&mut g, &mut dm);
            assert!(dm.orders.iter().any(|o| o.len() == 3 && o.contains(&top)));
            assert_eq!(&lib(&g, A)[..3], &v[..3]);
        }
        71327 => {
            spell(&mut g, c, vec![]);
            let mut dm = pick(false);
            resolve(&mut g, &mut dm);
            assert_eq!(lib(&g, A).len(), 6);
            assert_eq!(
                lib(&g, A).last().copied(),
                Some(*dm.seen.last().expect("revealed card"))
            );
        }
        74109 => {
            let b = seed(&mut g, B, 6);
            spell(&mut g, c, vec![]);
            resolve(&mut g, &mut pick(false));
            for (p, bottom) in [(A, v[0]), (B, b[0])] {
                assert_eq!(g.player(p).unwrap().life, 23);
                assert_eq!(lib(&g, p).len(), 6);
                assert_eq!(lib(&g, p).last(), Some(&bottom));
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "small" => small(c),
        "top" => top(c),
        "look" => look(c),
        "dig" => dig(c),
        "return" => returned(c),
        "lift" => lift(c),
        "mill" => mill(c),
        "single" => single(c),
        _ => unreachable!(),
    }
}
