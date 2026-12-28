//! Force physical faces to make every branch repeatable. These scenarios
//! test the rules for interpreting results, not statistical RNG quality.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackEventTarget, DecisionMaker, Effect, EffectContext, EffectExecutor,
    PlanarCardKind, PlayerFilter, StackEntry, StaticAbility, Target, TriggerEvent, check_triggers,
    decisions::context::{BooleanContext, SelectOptionsContext},
    effects::{FlipCoinEffect, RollDiceChooseResultEffect, execute_effect},
    events::{
        combat::CreatureAttackedEvent,
        other::{CoinFlippedEvent, DieRolledEvent},
    },
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        resolve_stack_entry_with,
    },
    triggers::Trigger,
};
use ironsmith_core::CoinFace::{Heads, Tails};

struct Decisions(bool);
impl DecisionMaker for Decisions {
    fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
        self.0 && ctx.can_accept
    }
    fn decide_options(&mut self, _: &GameState, _: &SelectOptionsContext) -> Vec<usize> {
        vec![0]
    }
}

fn fixture(route: &str, name: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn program(d: &CardDefinition, triggered: bool) -> ironsmith::resolution::ResolutionProgram {
    d.abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(x) if !triggered => Some(x.effects.clone()),
            AbilityKind::Triggered(x) if triggered => Some(x.effects.clone()),
            _ => None,
        })
        .unwrap()
}
fn resolve(g: &mut GameState, accept: bool) {
    resolve_stack_entry_with(g, &mut Decisions(accept))
        .unwrap()
        .expect_complete();
    assert!(g.stack.is_empty());
}
fn watch(g: &mut GameState, trigger: Trigger) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Roll observer")
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::triggered(trigger, vec![Effect::gain_life(1)]))
        .build();
    put(g, &d)
}
fn hits(g: &GameState, e: &TriggerEvent, source: ObjectId) -> usize {
    check_triggers(g, e)
        .iter()
        .filter(|t| t.source == source)
        .count()
}
fn roll(g: &mut GameState, source: ObjectId, sides: u32) -> TriggerEvent {
    let out = execute_effect(
        g,
        &Effect::roll_die(sides, PlayerFilter::You),
        &mut EffectContext::new(source, A, &mut Decisions(true)),
    )
    .unwrap();
    let mut rolls = out
        .events
        .into_iter()
        .filter(|e| e.downcast::<DieRolledEvent>().is_some());
    let event = rolls.next().unwrap();
    assert!(rolls.next().is_none());
    assert_eq!(event.downcast::<DieRolledEvent>().unwrap().sides, sides);
    event
}

fn numbers(c: &Case, key: &str) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    match key {
        "d20" | "d6" => {
            let sides = if key == "d20" { 20 } else { 6 };
            for face in 1..=sides {
                g.force_next_die_roll(face);
                let e = roll(&mut g, s, sides);
                let r = e.downcast::<DieRolledEvent>().unwrap();
                assert_eq!((r.natural_result, r.result), (face, face));
            }
            assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), sides);
        }
        "coin-is-not-die" => {
            let w = watch(&mut g, Trigger::player_rolls_die(PlayerFilter::You));
            let toss = FlipCoinEffect::face_only(PlayerFilter::You)
                .execute(&mut g, &mut EffectContext::new_default(s, A))
                .unwrap();
            assert_eq!(g.turn_store.turn_history.completed_coin_flip_count(A), 1);
            assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), 0);
            assert!(toss.events.iter().all(|e| hits(&g, e, w) == 0));
            let event = roll(&mut g, s, 6);
            assert_eq!(hits(&g, &event, w), 1);
        }
        "modified" => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Modifier")
                .card_types(vec![CardType::Enchantment])
                .with_ability(Ability::static_ability(
                    StaticAbility::die_roll_result_adjustment(
                        PlayerFilter::You,
                        1,
                        1,
                        true,
                        "Pay 1 life to adjust the result.",
                    ),
                ))
                .build();
            put(&mut g, &d);
            let natural = watch(
                &mut g,
                Trigger::player_rolls_highest_natural_result(PlayerFilter::You),
            );
            let six = watch(&mut g, Trigger::player_rolls_result(PlayerFilter::You, 6));
            g.force_next_die_roll(5);
            let e = roll(&mut g, s, 6);
            let r = e.downcast::<DieRolledEvent>().unwrap();
            assert_eq!((r.natural_result, r.result), (5, 6));
            assert_eq!((hits(&g, &e, natural), hits(&g, &e, six)), (0, 1));
            g.force_next_die_roll(6);
            let e = roll(&mut g, s, 6);
            assert_eq!((hits(&g, &e, natural), hits(&g, &e, six)), (1, 1));
        }
        "planar" => {
            let deck = |p: &str| {
                (0..10)
                    .map(|i| {
                        (
                            CardDefinitionBuilder::new(CardId::new(), format!("{p} Plane {i}"))
                                .card_types(vec![CardType::Sorcery])
                                .build(),
                            PlanarCardKind::Plane,
                        )
                    })
                    .collect::<Vec<_>>()
            };
            g.enable_planechase(vec![(A, deck("A")), (B, deck("B"))])
                .unwrap();
            g.reveal_starting_plane().unwrap();
            let any = watch(&mut g, Trigger::player_rolls_die(PlayerFilter::You));
            let six = watch(&mut g, Trigger::player_rolls_result(PlayerFilter::You, 6));
            g.force_next_die_roll(6);
            g.roll_planar_die(A, false).unwrap();
            let e = g
                .take_pending_trigger_events()
                .into_iter()
                .find(|e| e.downcast::<DieRolledEvent>().is_some())
                .unwrap();
            assert!(e.downcast::<DieRolledEvent>().unwrap().is_planar);
            assert_eq!((hits(&g, &e, any), hits(&g, &e, six)), (1, 0));
            g.force_next_die_roll(6);
            let e = roll(&mut g, s, 6);
            assert_eq!((hits(&g, &e, any), hits(&g, &e, six)), (1, 1));
        }
        _ => unreachable!(),
    }
}
fn ignored(c: &Case, key: &str) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let w = watch(&mut g, Trigger::player_rolls_die(PlayerFilter::You));
    let low = watch(&mut g, Trigger::player_rolls_result(PlayerFilter::You, 3));
    let highest = if key == "ignore-highest" {
        Some(put(&mut g, &c.def))
    } else {
        None
    };
    if key == "classes" {
        let class = fixture("barbarian-class", "Barbarian Class");
        put(&mut g, &class);
        put(&mut g, &class);
        g.force_next_die_roll(6);
    } else {
        put(&mut g, &fixture("pixie-guide", "Pixie Guide"));
    }
    g.force_next_die_roll(if highest.is_some() { 20 } else { 3 });
    g.force_next_die_roll(20);
    let e = roll(&mut g, s, 20);
    assert_eq!(e.downcast::<DieRolledEvent>().unwrap().result, 20);
    assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), 1);
    assert!(
        !g.turn_store
            .turn_history
            .player_rolled_result_this_turn(A, 3)
    );
    assert_eq!((hits(&g, &e, w), hits(&g, &e, low)), (1, 0));
    if let Some(id) = highest {
        assert_eq!(hits(&g, &e, id), 1);
    }
}

fn attack(source: ObjectId, d: &CardDefinition) -> StackEntry {
    StackEntry::ability(source, A, program(d, true)).with_triggering_event(
        TriggerEvent::new_with_provenance(
            CreatureAttackedEvent::new(source, AttackEventTarget::Player(B)),
            Default::default(),
        ),
    )
}
fn table() {
    let d = fixture("hoarding-ogre", "Hoarding Ogre");
    for (face, count) in [(1, 1), (9, 1), (10, 2), (19, 2), (20, 3)] {
        let mut g = game();
        let id = put(&mut g, &d);
        g.force_next_die_roll(face);
        g.push_to_stack(attack(id, &d));
        assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), 0);
        resolve(&mut g, true);
        assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), 1);
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&i| g.current_has_subtype(i, ironsmith::Subtype::Treasure))
                .count(),
            count
        );
    }
}
fn again() {
    let d = fixture("delina-wild-mage", "Delina, Wild Mage");
    for accept in [false, true] {
        let mut g = game();
        let id = put(&mut g, &d);
        let bear = creature(&mut g, "Copied Bear", 2, 2);
        for n in [15, 20, 14] {
            g.force_next_die_roll(n);
        }
        g.push_to_stack(attack(id, &d).with_targets(vec![Target::Object(bear)]));
        resolve(&mut g, accept);
        let n = if accept { 3 } else { 1 };
        assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), n);
        assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&i| i != bear && g.object(i).unwrap().name == "Copied Bear")
                .count(),
            n as usize
        );
    }
}
fn target(d: &CardDefinition, coin: bool) {
    for remove in [false, true] {
        let mut g = game();
        let id = put(&mut g, d);
        let victim = creature(&mut g, "Victim", 1, 9);
        let p = program(d, false);
        let reqs = extract_target_requirements_from_program_with_modes(&g, &p, A, Some(id), None);
        let mut entry = StackEntry::ability(id, A, p).with_targets(vec![Target::Object(victim)]);
        entry.target_assignments = build_target_assignments(&reqs, &entry.targets, 0).unwrap();
        g.push_to_stack(entry);
        if !coin {
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
        }
        if remove {
            g.move_object_by_effect(victim, Zone::Hand).unwrap();
        }
        g.force_next_die_roll(10);
        g.force_next_coin_flip(Heads);
        let completed = |g: &GameState| {
            if coin {
                g.turn_store.turn_history.completed_coin_flip_count(A)
            } else {
                g.turn_store.turn_history.completed_die_roll_count(A)
            }
        };
        assert_eq!(completed(&g), 0);
        resolve(&mut g, true);
        assert_eq!(completed(&g), u32::from(!remove));
        if !remove {
            assert_eq!(g.damage_on(victim), if coin { 2 } else { 5 });
        }
    }
}
fn flips(c: &Case, key: &str) {
    for player in [A, B] {
        for (face, called) in [(Heads, true), (Tails, true), (Heads, false)] {
            let mut g = game();
            let observer = put(&mut g, &c.def);
            let source = creature(&mut g, "Flipper", 1, 1);
            g.force_next_coin_flip(face);
            let effect = if called {
                FlipCoinEffect::new(PlayerFilter::You)
            } else {
                FlipCoinEffect::face_only(PlayerFilter::You)
            };
            let out = effect
                .execute(
                    &mut g,
                    &mut EffectContext::new(source, player, &mut Decisions(true)),
                )
                .unwrap();
            let e = out
                .events
                .iter()
                .find(|e| e.downcast::<CoinFlippedEvent>().is_some())
                .unwrap();
            let toss = e.downcast::<CoinFlippedEvent>().unwrap();
            assert_eq!(toss.call, called.then_some(Heads));
            assert_eq!(toss.winner, (called && face == Heads).then_some(player));
            assert_eq!(toss.loser, (called && face == Tails).then_some(player));
            let triggers = match key {
                "chance" => called && player == A && face == Heads,
                "minotaur" => called && player == A,
                "winner" => called && face == Heads,
                _ => unreachable!(),
            };
            assert_eq!(hits(&g, e, observer), usize::from(triggers));
        }
    }
}

pub(super) fn run(c: &Case) {
    let key = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    match key {
        "d20" | "d6" | "modified" | "coin-is-not-die" | "planar" => numbers(c, key),
        "classes" | "ignore" | "ignore-highest" => ignored(c, key),
        "table" => table(),
        "delina" => again(),
        "target" => target(&fixture("spiked-pit-trap", "Spiked Pit Trap"), false),
        "bangchuckers" => target(&c.def, true),
        "minotaur" | "chance" | "winner" => flips(c, key),
        "highest" => {
            let mut g = game();
            let observer = put(&mut g, &c.def);
            for value in [6, 5, 6] {
                g.force_next_die_roll(value);
            }
            let out = RollDiceChooseResultEffect::new(PlayerFilter::You, 3, 6)
                .with_total(None)
                .execute(&mut g, &mut EffectContext::new_default(observer, A))
                .unwrap();
            assert_eq!(
                out.events
                    .iter()
                    .map(|e| hits(&g, e, observer))
                    .sum::<usize>(),
                2
            );
        }
        "boompile" => {
            for face in [Heads, Tails] {
                let mut g = game();
                let id = put(&mut g, &c.def);
                let other = creature(&mut g, "Other", 2, 2);
                g.push_to_stack(StackEntry::ability(id, A, program(&c.def, false)));
                g.force_next_coin_flip(face);
                assert_eq!(g.turn_store.turn_history.completed_coin_flip_count(A), 0);
                resolve(&mut g, true);
                assert_eq!(g.turn_store.turn_history.completed_coin_flip_count(A), 1);
                for obj in [id, other] {
                    assert_eq!(g.battlefield.contains(&obj), face == Tails);
                }
            }
        }
        "edgar" => {
            let mut g = game();
            let edgar = put(&mut g, &c.def);
            let observer = put(&mut g, &fixture("chance-encounter", "Chance Encounter"));
            let mut flip = FlipCoinEffect::face_only(PlayerFilter::You);
            flip.count = 5;
            for _ in 0..5 {
                g.force_next_coin_flip(Tails);
            }
            let out = flip
                .execute(&mut g, &mut EffectContext::new_default(edgar, A))
                .unwrap();
            let events = out
                .events
                .iter()
                .filter_map(|e| e.downcast::<CoinFlippedEvent>())
                .collect::<Vec<_>>();
            assert_eq!(events.len(), 5);
            assert!(
                events
                    .iter()
                    .all(|e| e.face == Heads && e.winner == Some(A))
            );
            assert_eq!(
                out.events
                    .iter()
                    .map(|e| hits(&g, e, observer))
                    .sum::<usize>(),
                5
            );
        }
        _ => unreachable!(),
    }
}
