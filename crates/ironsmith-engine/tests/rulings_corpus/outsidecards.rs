//! The engine receives an already-selected outside-game pool in the player's
//! sideboard. These tests exercise that boundary, not deck registration.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind,
    CardType::*,
    CastingMethod, Color, DecisionMaker, Effect, LegalAction as Action, ManaCost, ManaSymbol as M,
    OptionalCostsPaid, StackEntry, Subtype, Supertype, Target, TotalCost, TriggerQueue,
    compute_legal_actions,
    costs::Cost,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, ColorsContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        add_lore_counters_and_check_chapters, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const OUT: Zone = Zone::OutsideGame;
const BF: Zone = Zone::Battlefield;
const HAND: Zone = Zone::Hand;
const LIB: Zone = Zone::Library;
fn named(route: &str, name: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn card(name: &str, t: CardType) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(2));
    if t == Creature {
        b = b.power_toughness(PowerToughness::fixed(2, 3));
    }
    if matches!(t, Instant | Sorcery) {
        b = b.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    b.build()
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn side(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = put(g, d, OUT);
    assert!(g.player(A).unwrap().sideboard.contains(&x));
    assert!(g.physical_card_viewable_by(x, A));
    assert!(!g.physical_card_viewable_by(x, B));
    x
}
fn queue(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn spell(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = put(g, d, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A));
    id
}
fn legal(g: &GameState, id: ObjectId) -> Option<Action> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,Action::CastSpell{spell_id,..} if *spell_id==id))
}
fn cast(g: &mut GameState, id: ObjectId) -> ObjectId {
    let key = g.object(id).unwrap().stable_id;
    let a = legal(g, id).expect("castable spell");
    act(g, A, a, &mut First).unwrap();
    queue(g);
    let x = g.find_object_by_stable_id(key).unwrap();
    assert!(g.stack.iter().any(|s| !s.is_ability && s.object_id == x));
    x
}
fn activate(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = put(g, d, BF);
    let (i, fx) = d
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(a) => Some((i, a.effects.clone())),
            _ => None,
        })
        .last()
        .unwrap();
    g.push_to_stack(StackEntry::ability(x, A, fx).with_ability_index(i));
    x
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn wish(c: &Case) {
    let t = match c.name.as_str() {
        "Burning Wish" => Sorcery,
        "Cunning Wish" => Instant,
        "Golden Wish" => Artifact,
        "Living Wish" => Creature,
        _ => Enchantment,
    };
    let d = card("Match", t);
    for found in [false, true] {
        let mut g = game();
        g.player_mut(A).unwrap().life = 19;
        let other = g.create_object_from_definition(&d, B, OUT);
        let mut forbidden = vec![];
        for z in [Zone::Ante, Zone::Exile, LIB, Zone::Graveyard] {
            forbidden.push(put(&mut g, &d, z));
        }
        if matches!(c.id, 9095 | 14584 | 15872 | 27910 | 39279) {
            let x = put(&mut g, &d, LIB);
            let key = g.object(x).unwrap().stable_id;
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::manifest_top_card_of_library(
                    ironsmith::PlayerFilter::You,
                )],
            ));
            resolve(&mut g);
            let id = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&id));
            g.phase_out(id);
            assert!(g.is_phased_out(id));
            forbidden.push(id);
        }
        if c.name != "Death Wish" {
            side(
                &mut g,
                &card("Wrong", if t == Sorcery { Instant } else { Sorcery }),
            );
        }
        let wanted = found.then(|| {
            let id = side(&mut g, &d);
            g.object(id).unwrap().stable_id
        });
        let src = spell(&mut g, &c.def);
        let key = g.object(src).unwrap().stable_id;
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), usize::from(found));
        assert!(g.player(B).unwrap().sideboard.contains(&other));
        assert!(forbidden.iter().all(|x| g.object(*x).is_some()));
        if let Some(k) = wanted {
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
        if c.name == "Death Wish" {
            assert_eq!(g.player(A).unwrap().life, 9);
        }
    }
}
struct Take(ObjectId);
impl DecisionMaker for Take {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.candidates.iter().any(|v| v.legal && v.id == self.0) {
            vec![self.0]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c.options.iter().find(|o| {
            o.legal && o.object_id == Some(self.0) && !o.description.starts_with("Do not apply ")
        }) {
            vec![o.index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn eldrazi(n: &str) -> CardDefinition {
    let mut d = card(n, Creature);
    d.card.subtypes.push(Subtype::Eldrazi);
    d
}
fn acquire(c: &Case) {
    let coax = matches!(c.id, 12113..=12115);
    let karn = matches!(c.id, 36067 | 36069);
    let angel = matches!(c.id, 38345 | 38346);
    let d = match c.id {
        12113..=12115 => eldrazi("Gift"),
        36067 | 36069 => card("Gift", Artifact),
        38345 | 38346 => c.def.clone(),
        73438 => card("Gift", Creature),
        27353 => {
            let mut d = card("Gift", Sorcery);
            d.card.mana_cost = Some(ManaCost::from_symbols(vec![M::Blue, M::White]));
            d
        }
        45789 => named("plains", "Plains"),
        _ => card("Gift", Sorcery),
    };
    let sources: &[Option<Zone>] = if c.id == 33647 {
        &[Some(LIB), Some(Zone::Graveyard), Some(OUT)]
    } else if coax || karn {
        &[None, Some(Zone::Exile), Some(OUT)]
    } else {
        &[None, Some(OUT)]
    };
    for &source in sources {
        let mut g = game();
        let other = g.create_object_from_definition(&d, B, OUT);
        if c.id == 38346 {
            for _ in 0..3 {
                put(&mut g, &d, LIB);
            }
        }
        if c.id == 33647 {
            for z in [LIB, Zone::Graveyard, OUT] {
                put(&mut g, &card("Other option", Instant), z);
            }
        }
        let hidden = if coax || karn {
            let ex = put(&mut g, &d, Zone::Exile);
            assert!(g.set_face_down(ex));
            g.grant_face_down_exile_view(ex, A);
            assert!(g.can_player_look_at_face_down_exiled_card(ex, A));
            Some(ex)
        } else {
            None
        };
        if coax {
            side(&mut g, &named("touch-of-the-void", "Touch of the Void"));
        }
        if matches!(c.id, 22406 | 27353 | 36067 | 36069 | 38345 | 38346 | 73438) {
            side(
                &mut g,
                &card("Wrong", if c.id == 22406 { Creature } else { Instant }),
            );
        }
        let id = source.map(|z| {
            if z == OUT {
                side(&mut g, &d)
            } else {
                put(&mut g, &d, z)
            }
        });
        let wanted = id.map(|i| g.object(i).unwrap().stable_id);
        match c.id {
            36067 | 36069 | 73438 => {
                activate(&mut g, &c.def);
            }
            38345 | 38346 | 45789 | 33641 | 33647 => {
                if angel || c.id == 45789 {
                    let x = put(&mut g, &c.def, HAND);
                    fund(&mut g, if angel { "2ww" } else { "2uur" });
                    cast(&mut g, x);
                    resolve(&mut g);
                    queue(&mut g);
                } else {
                    let x = put(&mut g, &c.def, HAND);
                    let receipt = g.move_object_with_etb_processing(x, BF).unwrap();
                    assert!(!receipt.pending && receipt.programs.is_empty());
                    receipt.original.into_result().unwrap();
                    queue(&mut g);
                }
                assert_eq!(g.stack.len(), 1);
            }
            67386 | 67390 => {
                let x = put(&mut g, &c.def, BF);
                let mut q = TriggerQueue::new();
                add_lore_counters_and_check_chapters(&mut g, x, 3, &mut q).unwrap();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                q.entries.retain(|e| {
                    e.source == x
                        && e.ability
                            .trigger
                            .saga_chapters()
                            .is_some_and(|v| v.contains(&3))
                });
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            }
            41277 => {
                let x = put(&mut g, &c.def, Zone::Stack);
                g.push_to_stack(StackEntry::new(x, A).with_chosen_modes(Some(vec![1])));
            }
            22406 => {
                spell(&mut g, &c.faces[1]);
            }
            _ => {
                spell(&mut g, &c.def);
            }
        }
        if let Some(id) = id {
            resolve_stack_entry_with(&mut g, &mut Take(id))
                .unwrap()
                .expect_complete();
        } else {
            resolve(&mut g);
        }
        assert!(g.player(B).unwrap().sideboard.contains(&other));
        if let Some(x) = hidden {
            assert!(g.exile.contains(&x));
        }
        let top = matches!(c.id, 67386 | 67390);
        if let Some(key) = wanted {
            let now = g.find_object_by_stable_id(key).unwrap();
            if top {
                assert_eq!(g.player(A).unwrap().library.last(), Some(&now));
                assert!(!g.physical_card_viewable_by(now, B));
            } else {
                assert!(g.player(A).unwrap().hand.contains(&now));
            }
        }
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            usize::from(source.is_some() && !top)
        );
        if angel && c.id == 38346 {
            assert_eq!(g.player(A).unwrap().library.len(), 3);
        }
    }
}
fn many(c: &Case) {
    let mut g = game();
    let turtles = c.id == 70210;
    let research = matches!(c.id, 53311 | 53312);
    let mut keys = vec![];
    for i in 0..if turtles {
        4
    } else if research {
        5
    } else {
        2
    } {
        let d = if turtles {
            CardDefinitionBuilder::new(CardId::new(), format!("Legend {i}"))
                .card_types(vec![Creature])
                .supertypes(vec![Supertype::Legendary])
                .power_toughness(PowerToughness::fixed(1, 2))
                .build()
        } else if i == 0 {
            named("island", "Island")
        } else {
            card(&format!("Option {i}"), Instant)
        };
        let id = if turtles && i < 2 {
            put(&mut g, &d, LIB)
        } else {
            side(&mut g, &d)
        };
        keys.push(g.object(id).unwrap().stable_id);
    }
    let ex = put(&mut g, &card("Not outside", Creature), Zone::Exile);
    spell(&mut g, &c.def);
    resolve(&mut g);
    assert!(g.exile.contains(&ex));
    let player = g.player(A).unwrap();
    let (hand, library, out) = if research {
        (0, 4, 1)
    } else if turtles {
        (2, 2, 0)
    } else {
        (1, 0, 1)
    };
    assert_eq!(
        (
            player.hand.len(),
            player.library.len(),
            player.sideboard.len()
        ),
        (hand, library, out)
    );
    for k in keys {
        let x = g.find_object_by_stable_id(k).unwrap();
        assert!(
            player.hand.contains(&x)
                || player.library.contains(&x)
                || player.sideboard.contains(&x)
        );
    }
}
fn play(c: &Case) {
    let mut g = game();
    let holo = matches!(c.id, 67026 | 67027);
    let x = side(&mut g, &card("First", Creature));
    let y = side(&mut g, &card("Second", Artifact));
    let z = side(&mut g, &card("Instant", Instant));
    let l = side(&mut g, &named("forest", "Forest"));
    let play_land = |g: &GameState| {
        compute_legal_actions(g, A)
            .unwrap()
            .contains(&Action::PlayLand { land_id: l })
    };
    assert!(!play_land(&g));
    if holo {
        put(&mut g, &c.def, BF);
    } else {
        let d = if c.id == 71575 {
            put(&mut g, &c.def, BF);
            named("wish", "Wish")
        } else {
            c.def.clone()
        };
        spell(&mut g, &d);
        resolve(&mut g);
    }
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.player(A).unwrap().sideboard.len(), 4);
    assert!(play_land(&g));
    assert!(legal(&g, x).is_none());
    fund(&mut g, "2");
    assert!(legal(&g, x).is_some() && legal(&g, y).is_some());
    let mut t = g.clone();
    t.turn.active_player = B;
    assert!(legal(&t, x).is_none());
    assert_eq!(legal(&t, z).is_some(), !holo);
    assert!(!play_land(&t));
    let id = cast(&mut g, y);
    assert_eq!(g.cast_origin_snapshot(id).unwrap().zone, OUT);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    if c.id == 71575 {
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g);
        assert_eq!(g.player(B).unwrap().life, 19);
    }
    resolve(&mut g);
    fund(&mut g, "2");
    assert!(legal(&g, x).is_none() && !play_land(&g));
    if c.id == 71575 {
        let id = put(&mut g, &card("Ordinary", Creature), HAND);
        cast(&mut g, id);
        assert_eq!(g.stack.len(), 1);
    }
}
fn spawn(c: &Case) {
    for rule in [false, true] {
        let mut g = game();
        g.turn.active_player = B;
        if rule {
            put(&mut g, &named("rule-of-law", "Rule of Law"), BF);
        }
        let mut d = eldrazi("First");
        if c.id == 61246 {
            d.optional_costs
                .push(ironsmith::OptionalCost::kicker(TotalCost::from_cost(
                    Cost::life(2),
                )));
            d.alternative_casts.extend(
                CardDefinitionBuilder::new(CardId::new(), "Blitz")
                    .blitz(ManaCost::new())
                    .build()
                    .alternative_casts,
            );
        }
        let x = side(&mut g, &d);
        let y = side(&mut g, &eldrazi("Second"));
        let other = side(&mut g, &card("Not Eldrazi", Creature));
        let ex = put(&mut g, &d, Zone::Exile);
        let a = g.object(x).unwrap().stable_id;
        let b = g.object(y).unwrap().stable_id;
        activate(&mut g, &c.def);
        resolve(&mut g);
        let n = if rule { 1 } else { 2 };
        assert_eq!(g.stack.len(), n);
        assert!(g.exile.contains(&ex) && g.player(A).unwrap().sideboard.contains(&other));
        assert_eq!(g.turn_store.turn_history.spells_cast_by_player(A), n as u32);
        if !rule {
            if c.id == 61246 {
                let first = g
                    .stack
                    .iter()
                    .find(|e| g.object(e.object_id).unwrap().name == "First")
                    .unwrap();
                assert!(first.optional_costs_paid.was_kicked());
                assert!(!matches!(
                    first.casting_method,
                    CastingMethod::Alternative(_)
                ));
                assert_eq!(g.player(A).unwrap().life, 18);
            }
            let last = g.object(g.stack[1].object_id).unwrap().stable_id;
            assert!(last == a || last == b);
            resolve(&mut g);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(last).unwrap())
            );
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
            for key in [a, b] {
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(key).unwrap())
                );
            }
        }
    }
}
fn draw(c: &Case) {
    let mut g = game();
    if c.id == 54098 {
        let gift = side(&mut g, &card("Replacement", Artifact));
        let key = g.object(gift).unwrap().stable_id;
        let normal = put(&mut g, &card("Normal", Creature), LIB);
        let src = put(&mut g, &c.def, BF);
        fund(&mut g, "5");
        let a = compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,Action::ActivateAbility{source,..} if *source==src))
            .unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        resolve(&mut g);
        assert!(g.player(A).unwrap().hand.is_empty());
        assert!(g.player(A).unwrap().sideboard.contains(&gift));
        for _ in 0..2 {
            let id = g.new_object_id();
            g.push_to_stack(StackEntry::ability(id, A, vec![Effect::draw(1)]));
            resolve(&mut g);
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
            assert_eq!(
                g.player(A).unwrap().library.contains(&normal),
                g.player(A).unwrap().hand.len() == 1
            );
        }
        return;
    }
    let d = put(&mut g, &card("Only", Creature), Zone::Graveyard);
    let key = g.object(d).unwrap().stable_id;
    let x = spell(&mut g, &c.def);
    let wish = g.object(x).unwrap().stable_id;
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    assert!(
        g.player(A)
            .unwrap()
            .hand
            .contains(&g.find_object_by_stable_id(key).unwrap())
    );
    assert!(
        g.player(A)
            .unwrap()
            .graveyard
            .contains(&g.find_object_by_stable_id(wish).unwrap())
    );
}
fn lesson(c: &Case) {
    if c.id <= 21020 {
        for learn in [false, true] {
            let mut g = game();
            let x = if learn {
                side(&mut g, &c.def)
            } else {
                put(&mut g, &c.def, LIB)
            };
            let key = g.object(x).unwrap().stable_id;
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![if learn {
                    Effect::learn()
                } else {
                    Effect::draw(1)
                }],
            ));
            resolve(&mut g);
            let id = g.find_object_by_stable_id(key).unwrap();
            assert!(g.player(A).unwrap().hand.contains(&id));
            assert!(legal(&g, id).is_none());
            fund(&mut g, "2");
            cast(&mut g, id);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 22);
        }
    } else {
        for available in [true, false] {
            let mut g = game();
            let x = put(&mut g, &c.def, HAND);
            let key = g.object(x).unwrap().stable_id;
            fund(&mut g, "3r");
            cast(&mut g, x);
            resolve(&mut g);
            queue(&mut g);
            assert_eq!(g.stack.len(), 1);
            let phoenix = g.find_object_by_stable_id(key).unwrap();
            let gy = g.move_object_by_effect(phoenix, Zone::Graveyard).unwrap();
            if !available {
                g.move_object_by_effect(gy, Zone::Exile).unwrap();
            }
            resolve_stack_entry_with(&mut g, &mut Take(gy))
                .unwrap()
                .expect_complete();
            assert_eq!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap()),
                available
            );
        }
    }
}
struct Pass;
impl DecisionMaker for Pass {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        false
    }
}
fn djinn(c: &Case) {
    if c.id == 17662 {
        for n in 0..3 {
            let mut g = game();
            if n == 1 {
                g.turn.active_player = B;
            }
            if n == 2 {
                let l = put(&mut g, &named("forest", "Forest"), HAND);
                act(&mut g, A, Action::PlayLand { land_id: l }, &mut First).unwrap();
            }
            let x = put(&mut g, &named("island", "Island"), LIB);
            let key = g.object(x).unwrap().stable_id;
            activate(&mut g, &c.def);
            resolve(&mut g);
            let id = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(id).unwrap().zone,
                if n == 0 { BF } else { Zone::Exile }
            );
        }
    } else {
        for n in 0..3 {
            let mut g = game();
            g.turn.active_player = B;
            let d = if n == 2 {
                named("mandate-of-peace", "Mandate of Peace")
            } else {
                card("Wish", Creature)
            };
            let x = put(&mut g, &d, LIB);
            let key = g.object(x).unwrap().stable_id;
            activate(&mut g, &c.def);
            if n == 1 {
                resolve_stack_entry_with(&mut g, &mut Pass)
                    .unwrap()
                    .expect_complete();
            } else {
                resolve(&mut g);
            }
            let now = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(now).unwrap().zone,
                if n == 0 { Zone::Stack } else { Zone::Exile }
            );
            if n == 1 {
                g.turn.active_player = A;
                fund(&mut g, "2");
                assert!(legal(&g, now).is_none());
            }
        }
    }
}
struct Votes {
    answers: Vec<(PlayerId, bool)>,
}
impl DecisionMaker for Votes {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        let (p, answer) = self.answers.remove(0);
        assert_eq!(p, c.player);
        answer
    }
}
fn develop(c: &Case) {
    for draws in 0..=3 {
        let mut g = if c.id == 53309 { game() } else { three() };
        let mut answers = vec![];
        for i in 0..3 {
            put(&mut g, &card("Draw", Instant), LIB);
            let first = i < draws && (c.id == 53309 || i % 2 == 0);
            answers.push((B, first));
            if c.id == 53310 && !first {
                answers.push((PlayerId(2), i < draws));
            }
        }
        spell(&mut g, &c.faces[1]);
        let mut dm = Votes { answers };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(dm.answers.is_empty());
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            draws,
            "Development left {} cards in the library and made {} tokens",
            g.player(A).unwrap().library.len(),
            g.battlefield.len()
        );
        assert_eq!(g.battlefield.len(), 3 - draws);
    }
}
struct Mix;
impl DecisionMaker for Mix {
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        assert!(!c.same_color);
        assert_eq!(c.count, 2);
        vec![Color::Black, Color::Green]
    }
}
struct Repeat(bool);
impl DecisionMaker for Repeat {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        if !c.can_accept || c.player != A {
            return false;
        }
        if c.description.to_lowercase().contains("repeat") {
            std::mem::take(&mut self.0)
        } else {
            true
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        First.decide_objects(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        First.decide_options(g, c)
    }
}
fn ritual(c: &Case) {
    let mut g = game();
    match c.id {
        14486 => {
            let x = put(&mut g, &card("Cheap", Creature), BF);
            let y = g.create_object_from_definition(&card("Other", Artifact), B, BF);
            let l = put(&mut g, &named("forest", "Forest"), BF);
            spell(&mut g, &c.def);
            resolve_stack_entry_with(&mut g, &mut Mix)
                .unwrap()
                .expect_complete();
            assert!(
                !g.battlefield.contains(&x)
                    && !g.battlefield.contains(&y)
                    && g.battlefield.contains(&l)
            );
            let p = &g.player(A).unwrap().mana_pool;
            assert_eq!((p.black, p.green), (1, 1));
        }
        22857 => {
            for n in [0, 1] {
                let mut g = game();
                for _ in 0..8 {
                    put(&mut g, &card("Selection", Instant), LIB);
                }
                let id = put(&mut g, &c.def, Zone::Stack);
                let i = c
                    .def
                    .optional_costs
                    .iter()
                    .position(|p| p.kind == ironsmith_core::OptionalCostKind::Bargain)
                    .unwrap();
                let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
                paid.pay_times(i, n);
                g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
                g.push_to_stack(StackEntry::new(id, A).with_optional_costs_paid(paid));
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 2);
                assert_eq!(g.player(A).unwrap().library.len(), 6);
            }
        }
        24696..=24698 => {
            let mut g = three();
            let x = put(&mut g, &card("One", Creature), BF);
            let y = put(&mut g, &card("Two", Enchantment), BF);
            let id = put(&mut g, &c.def, HAND);
            fund(&mut g, "2bb");
            cast(&mut g, id);
            assert_eq!(g.stack[0].targets, vec![Target::Player(B)]);
            assert!(g.battlefield.contains(&x) && g.battlefield.contains(&y));
            resolve_stack_entry_with(&mut g, &mut Repeat(true))
                .unwrap()
                .expect_complete();
            assert!(g.battlefield.is_empty());
            assert_eq!(g.player(B).unwrap().life, 16);
            assert_eq!(g.player(PlayerId(2)).unwrap().life, 20);
        }
        50961 => {
            let ritual = put(&mut g, &c.def, HAND);
            let mut d = card("Payoff", Creature);
            d.card.mana_cost = Some(ManaCost::from_generic(3));
            let payoff = put(&mut g, &d, HAND);
            fund(&mut g, "1r");
            assert!(legal(&g, payoff).is_none());
            assert!(legal(&g, ritual).is_some());
            cast(&mut g, ritual);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().mana_pool.red, 3);
            cast(&mut g, payoff);
        }
        56513 | 65446 => {
            let d = if c.id == 65446 {
                named("scarscale-ritual", "Scarscale Ritual")
            } else {
                c.def.clone()
            };
            let id = put(&mut g, &d, HAND);
            fund(&mut g, "1u");
            g.create_object_from_definition(&card("Opponent", Creature), B, BF);
            if c.id == 65446 {
                let only = put(&mut g, &c.def, BF);
                g.refresh_continuous_state().unwrap();
                assert!(!g.can_have_counters_placed(only));
            }
            assert!(legal(&g, id).is_none());
            let x = creature(&mut g, "Legal", 2, 3);
            cast(&mut g, id);
            assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 1);
        }
        _ => unreachable!(),
    }
}
struct Empty;
impl DecisionMaker for Empty {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert!(c.requirements.iter().all(|r| r.min_targets == 0));
        vec![]
    }
}
fn other(c: &Case) {
    let mut g = game();
    let activation = |g: &GameState, id: ObjectId| {
        compute_legal_actions(g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,Action::ActivateAbility{source,..}if *source==id))
    };
    if c.id == 22407 {
        fund(&mut g, "1u");
        for _ in 0..2 {
            put(&mut g, &card("Discard", Creature), HAND);
        }
        for z in [HAND, Zone::Exile, Zone::Graveyard, BF] {
            let id = put(&mut g, &c.def, z);
            assert_eq!(activation(&g, id).is_some(), z == BF);
        }
    } else {
        let x = put(&mut g, &c.def, BF);
        let before = g.counter_count(x, CounterType::Loyalty);
        let a = activation(&g, x).unwrap();
        act(&mut g, A, a, &mut Empty).unwrap();
        assert_eq!(g.counter_count(x, CounterType::Loyalty), before + 1);
        assert!(g.stack[0].targets.is_empty());
        resolve(&mut g);
        assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 0);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "wish" => wish(c),
        "acquire" => acquire(c),
        "many" => many(c),
        "play" => play(c),
        "spawn" => spawn(c),
        "draw" => draw(c),
        "lesson" => lesson(c),
        "djinn" => djinn(c),
        "develop" => develop(c),
        "ritual" => ritual(c),
        "other" => other(c),
        _ => panic!("unknown outside-game case"),
    }
}
