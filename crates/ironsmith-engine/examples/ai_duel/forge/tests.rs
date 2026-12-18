// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::{
    Agent, Seat,
    curriculum::{creature, mana},
    finishers::tests::compile,
};
use ironsmith::{combat_state::AttackTarget, decision::DecisionMaker};

// create_object_from_definition initializes printed loyalty. The Java
// fixtures set the current value directly, independently of printed value.
fn set_loyalty(g: &mut GameState, id: ObjectId, n: u32) {
    use ironsmith::object::CounterType::Loyalty;
    let current = g.counter_count(id, Loyalty);
    if current > n {
        g.remove_counters(id, Loyalty, current - n, None, None);
    } else if n > current {
        g.add_counters(id, Loyalty, n - current);
    }
    assert_eq!(g.counter_count(id, Loyalty), n);
}

fn setup() -> (GameState, PlayerId, PlayerId, Agent<'static>) {
    setup_profile(Profile::Default)
}

const PROFILES: [(Profile, &str); 4] = [
    (Profile::Default, include_str!("reference/default.txt")),
    (Profile::Cautious, include_str!("reference/Cautious.txt")),
    (Profile::Reckless, include_str!("reference/Reckless.txt")),
    (
        Profile::Experimental,
        include_str!("reference/Experimental.txt"),
    ),
];

fn java_profile(name: &str) -> Profile {
    match name {
        "Default" => Profile::Default,
        "Cautious" => Profile::Cautious,
        "Experimental" => Profile::Experimental,
        "Reckless" => Profile::Reckless,
        _ => panic!("unknown Java profile {name}"),
    }
}

fn setup_profile(profile: Profile) -> (GameState, PlayerId, PlayerId, Agent<'static>) {
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    let [p, q] = [0, 1].map(PlayerId::from_index);
    g.turn.active_player = p;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    (g, p, q, Agent::new([Seat::Forge(profile); 2], 7, false))
}

fn cast(id: ObjectId) -> LegalAction {
    LegalAction::CastSpell {
        spell_id: id,
        from_zone: Zone::Hand,
        casting_method: ironsmith::CastingMethod::Normal,
    }
}

#[test]
fn reference_java_scores_and_redraws() {
    let (mut g, p, _, _) = setup();
    let mut cases = 0;
    for (profile, fixture) in PROFILES {
        for line in fixture.lines() {
            if !line.starts_with("mulligan ") && !line.contains('=') {
                continue;
            }
            if let Some((keyword, expected)) = line.split_once('=') {
                let b = creature("Probe", (3, 2)).mana_cost(mana(3));
                let c = match keyword {
                    "" => b,
                    "Flying" => b.flying(),
                    "Vigilance" => b.vigilance(),
                    "Trample" => b.trample(),
                    "Lifelink" => b.lifelink(),
                    "Double strike" => b.double_strike(),
                    "First strike" => b.first_strike(),
                    "Deathtouch" => b.deathtouch(),
                    "Defender" => b.defender(),
                    "Indestructible" => b.indestructible(),
                    "Menace" => b.menace(),
                    "Reach" => b.reach(),
                    "Hexproof" => b.hexproof(),
                    "Infect" => b.infect(),
                    "Shroud" => b.shroud(),
                    "Fear" => b.fear(),
                    "Wither" => b.wither(),
                    "Intimidate" => b.intimidate(),
                    _ => panic!("Unexpected reference keyword {keyword}"),
                }
                .build();
                let id = g.create_object_from_definition(&c, p, Zone::Battlefield);
                assert_eq!(
                    body(&g, id).value,
                    expected.parse::<i32>().unwrap(),
                    "{keyword}"
                );
                cases += 1;
            } else {
                let parts: Vec<_> = line.split_whitespace().collect();
                assert_eq!(parts[0], "mulligan");
                let lands = parts[1].parse().unwrap();
                let bottom = parts[2].parse().unwrap();
                for (held, v) in parts[3].chars().enumerate() {
                    assert_eq!(
                        mulligan(profile, 7, held, bottom, 32, lands),
                        v == '1',
                        "{profile:?} {line}, held {held}"
                    );
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 178 * PROFILES.len());
}

#[test]
fn damage_values_lethal_over_removal_and_avoids_wasting_damage() {
    let (mut g, p, q, mut ai) = setup();
    let bolt = compile(
        "Spark",
        "Mana cost: {R}\nType: Instant\nSpark deals 3 damage to any target.",
    );
    let id = g.create_object_from_definition(&bolt, p, Zone::Hand);
    let a = g.create_object_from_definition(&creature("Big", (6, 5)).build(), q, Zone::Battlefield);
    let b =
        g.create_object_from_definition(&creature("Small", (4, 2)).build(), q, Zone::Battlefield);
    let ctx = TargetsContext::new(
        p,
        id,
        "",
        vec![TargetRequirementContext::single(
            "",
            vec![
                Target::Player(p),
                Target::Player(q),
                Target::Object(a),
                Target::Object(b),
            ],
        )],
    );
    assert_eq!(ai.decide_targets(&g, &ctx), [Target::Object(b)]);
    g.players[q.index()].life = 3;
    assert_eq!(ai.decide_targets(&g, &ctx), [Target::Player(q)]);
    let mut menu = PriorityContext::new(&g, p, vec![LegalAction::PassPriority, cast(id)]).unwrap();
    menu.payment_proven_actions = Some(vec![LegalAction::PassPriority]);
    assert_eq!(ai.decide_priority(&g, &menu), LegalAction::PassPriority);
    menu.payment_proven_actions = None;
    assert_eq!(ai.decide_priority(&g, &menu), cast(id));
}

#[test]
fn compiled_removal_waits_for_a_legal_enemy_and_draw_targets_self() {
    let (mut g, p, q, mut ai) = setup();
    // A small attacker would now be lethal, so removal is urgent.
    g.players[p.index()].life = 2;
    let removal = compile(
        "Answer",
        "Mana cost: {B}\nType: Instant\nDestroy target creature with total power and toughness 5 or less.",
    );
    let id = g.create_object_from_definition(&removal, p, Zone::Hand);
    let small = creature("Small", (2, 2)).build();
    g.create_object_from_definition(&small, p, Zone::Battlefield);
    g.create_object_from_definition(&creature("Large", (4, 4)).build(), q, Zone::Battlefield);
    let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
    assert_eq!(ai.decide_priority(&g, &ctx), LegalAction::PassPriority);
    g.create_object_from_definition(&small, q, Zone::Battlefield);
    assert_eq!(ai.decide_priority(&g, &ctx), cast(id));
    let draw = compile(
        "Study",
        "Mana cost: {U}\nType: Sorcery\nTarget player draws two cards.",
    );
    let id = g.create_object_from_definition(&draw, p, Zone::Stack);
    g.create_object_from_definition(&small, p, Zone::Library);
    let c = TargetsContext::new(
        p,
        id,
        "",
        vec![TargetRequirementContext::single(
            "",
            vec![Target::Player(q), Target::Player(p)],
        )],
    );
    assert_eq!(ai.decide_targets(&g, &c), [Target::Player(p)]);
}

#[test]
fn resolves_modes_against_their_own_target_requirements() {
    let (mut g, p, q, mut ai) = setup();
    let modal = compile(
        "Choice",
        "Mana cost: {1}{R}\nType: Instant\nChoose one —\n• Choice deals 3 damage to target creature.\n• Destroy target artifact.",
    );
    let id = g.create_object_from_definition(&modal, p, Zone::Hand);
    let small = creature("Ally", (2, 2)).build();
    g.create_object_from_definition(&small, p, Zone::Battlefield);
    let rock = compile("Rock", "Mana cost: {2}\nType: Artifact\n{T}: Add {C}.");
    g.create_object_from_definition(&rock, q, Zone::Battlefield);
    let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
    assert_eq!(ai.decide_priority(&g, &ctx), cast(id));
    let stack_id = g.move_object_by_game_rule(id, Zone::Stack).unwrap();
    assert_ne!(stack_id, id);
    let menu = SelectOptionsContext::new(
        p,
        Some(stack_id),
        "",
        vec![SelectableOption::new(0, ""), SelectableOption::new(1, "")],
        1,
        1,
    );
    assert_eq!(ai.decide_options(&g, &menu), [1]);
}

#[test]
fn evaluates_only_objects_affected_by_a_sweeper() {
    let (mut g, p, q, mut ai) = setup();
    let wipe = compile(
        "Clean Slate",
        "Mana cost: {2}{W}{W}\nType: Sorcery\nDestroy all creatures.",
    );
    let id = g.create_object_from_definition(&wipe, p, Zone::Hand);
    let small = creature("Scout", (1, 1)).build();
    let big = creature("Giant", (5, 5)).build();
    g.create_object_from_definition(&small, p, Zone::Battlefield);
    let rock = compile("Monolith", "Mana cost: {8}\nType: Artifact\n{T}: Add {C}.");
    g.create_object_from_definition(&rock, q, Zone::Battlefield);
    let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
    assert_eq!(ai.decide_priority(&g, &ctx), LegalAction::PassPriority);
    g.create_object_from_definition(&big, q, Zone::Battlefield);
    // DestroyAllAi holds the wipe until the creature value gained exceeds 200.
    assert_eq!(ai.decide_priority(&g, &ctx), LegalAction::PassPriority);
    g.create_object_from_definition(&big, q, Zone::Battlefield);
    assert_eq!(ai.decide_priority(&g, &ctx), cast(id));
}

#[test]
fn attacks_with_evasion_and_respects_joint_block_requirements() {
    let (mut g, p, q, mut ai) = setup();
    let id = g.create_object_from_definition(
        &creature("Wing", (2, 2)).flying().build(),
        p,
        Zone::Battlefield,
    );
    let wall =
        g.create_object_from_definition(&creature("Wall", (5, 5)).build(), q, Zone::Battlefield);
    let menu = AttackersContext::new(
        p,
        vec![AttackerOptionContext {
            creature: id,
            creature_name: String::new(),
            valid_targets: vec![AttackTarget::Player(q)],
            must_attack: false,
        }],
    );
    assert_eq!(ai.decide_attackers(&g, &menu).len(), 1);
    let enemy = g.create_object_from_definition(
        &creature("Brute", (4, 4)).menace().build(),
        q,
        Zone::Battlefield,
    );
    let mut menu = BlockersContext::new(
        p,
        vec![BlockerOptionContext {
            attacker: enemy,
            attacker_name: String::new(),
            valid_blockers: vec![(id, String::new())],
            min_blockers: 2,
        }],
    );
    g.players[p.index()].life = 3;
    assert!(ai.decide_blockers(&g, &menu).is_empty());
    let other =
        g.create_object_from_definition(&creature("Friend", (3, 3)).build(), p, Zone::Battlefield);
    menu.blocker_options[0]
        .valid_blockers
        .push((other, String::new()));
    let pair = ai.decide_blockers(&g, &menu);
    assert_eq!(pair.len(), 2);
    assert_ne!(pair[0].blocker, pair[1].blocker);
    assert!(
        pair.iter()
            .all(|b| b.blocker != wall && b.blocking == enemy)
    );
}

#[test]
fn controller_supports_later_seats_and_rechecks_after_cancel() {
    let mut game = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    let [a, b, c, d] = [0, 1, 2, 3].map(PlayerId::from_index);
    game.turn.active_player = d;
    game.turn.phase = Phase::FirstMain;
    game.turn.turn_number = 4;
    game.turn.step = None;
    let mut ai = ForgeController::new(7);
    ai.set_seat(d, Profile::Default, &[]);
    game.players[b.index()].life = 6;
    game.players[c.index()].life = 1;
    game.players[c.index()].has_lost = true;
    let creature = creature("Unit", (3, 3)).build();
    let own = game.create_object_from_definition(&creature, d, Zone::Battlefield);
    game.remove_summoning_sickness(own);
    let attack = AttackersContext::new(
        d,
        vec![AttackerOptionContext {
            creature: own,
            creature_name: "Unit".into(),
            valid_targets: vec![AttackTarget::Player(b), AttackTarget::Player(a)],
            must_attack: false,
        }],
    );
    let declared = ai.decide_attackers(&game, &attack);
    assert_eq!(declared.len(), 1);
    assert_eq!(declared[0].target, AttackTarget::Player(b));
    let land = game.create_object_from_definition(&crate::deck(false)[0], d, Zone::Hand);
    let play = LegalAction::PlayLand { land_id: land };
    game.turn.phase = Phase::NextMain;
    let menu =
        PriorityContext::new(&game, d, vec![play.clone(), LegalAction::PassPriority]).unwrap();
    assert_eq!(ai.decide_priority(&game, &menu), play);
    ai.on_action_cancelled(&game, "cancelled");
    assert_eq!(ai.decide_priority(&game, &menu), LegalAction::PassPriority);
    game.turn.turn_number += 1;
    assert_eq!(ai.decide_priority(&game, &menu), play);
}

#[test]
fn plays_full_duels_without_weights() {
    for (seed, decks) in [
        (48, [crate::spell_deck(true), crate::spell_deck(false)]),
        (
            49,
            [
                crate::interaction::deck(true),
                crate::interaction::deck(false),
            ],
        ),
    ] {
        let mut agent = Agent::new([Seat::Forge(Profile::Default); 2], seed, false);
        agent.spells = true;
        let result = crate::duel::play(crate::deal(seed, &decks), &mut agent);
        assert!(result.is_ok(), "{seed} {result:?}");
        assert!(agent.ready().is_ok());
        assert_eq!(agent.searched, [0, 0]);
    }
}

#[test]
fn reference_java_scry_and_mulligan_returns() {
    let land = crate::deck(false)[0].clone();
    let probe = creature("Probe", (3, 2)).mana_cost(mana(3)).build();
    let mut cases = 0;
    for (profile, fixture) in PROFILES {
        for line in fixture.lines() {
            let parts: Vec<_> = line.split_whitespace().collect();
            if !matches!(parts[0], "scry" | "bottom") {
                continue;
            }
            let count = parts[1].parse::<usize>().unwrap();
            for (held, expected) in parts[2].chars().enumerate() {
                let (mut g, p, _, mut ai) = setup_profile(profile);
                let mut cards = vec![];
                for i in 0..7 {
                    let card = if i < held { &land } else { &probe };
                    let id = g.create_object_from_definition(card, p, Zone::Hand);
                    cards.push(SelectableObject::new(id, card.name()));
                }
                let actual = if parts[0] == "scry" {
                    for _ in 0..count {
                        g.create_object_from_definition(&land, p, Zone::Battlefield);
                    }
                    let id = g.create_object_from_definition(&land, p, Zone::Library);
                    usize::from(library::Scry::new(&g, p, &ai.forge[p.index()]).bottom(&g, p, id))
                } else {
                    let menu = SelectObjectsContext::new(
                        p,
                        None,
                        format!("Choose {count} card(s) to put on the bottom of your library"),
                        cards,
                        count,
                        Some(count),
                    );
                    let picks = ai.decide_objects(&g, &menu);
                    assert_eq!(picks.len(), count);
                    picks
                        .iter()
                        .filter(|&&id| g.object(id).unwrap().is_land())
                        .count()
                };
                assert_eq!(
                    actual,
                    expected.to_digit(10).unwrap() as usize,
                    "{profile:?} {line} with {held} lands"
                );
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 104 * PROFILES.len());
}

#[test]
fn reference_java_attack_and_block_declarations() {
    let mut cases = 0;
    for (profile, fixture) in PROFILES {
        for line in fixture.lines() {
            let words: Vec<_> = line.split_whitespace().collect();
            if !matches!(words[0], "attack" | "block") {
                continue;
            }
            let attack = words[0] == "attack";
            for (i, expected) in words[2].chars().enumerate() {
                let (mut g, p, q, mut ai) = setup_profile(profile);
                let n = i as i32 + i32::from(!attack);
                let vanilla = |name, pt| creature(name, pt).mana_cost(mana(3));
                let unit = vanilla("Unit", if attack { (3, 2) } else { (n, n) });
                let unit = match words[1] {
                    "Vanilla" => unit,
                    "Flying" => unit.flying(),
                    "Deathtouch" => unit.deathtouch(),
                    "Menace" => unit.menace(),
                    "First_strike" => unit.first_strike(),
                    "Double_strike" => unit.double_strike(),
                    "Indestructible" => unit.indestructible(),
                    "Trample" => unit.trample(),
                    other => panic!("Unexpected fixture keyword {other}"),
                }
                .build();
                let own = g.create_object_from_definition(&unit, p, Zone::Battlefield);
                let foe = (n > 0).then(|| {
                    g.create_object_from_definition(
                        &vanilla("Other", if attack { (n, n) } else { (3, 2) }).build(),
                        q,
                        Zone::Battlefield,
                    )
                });
                g.turn.phase = Phase::Combat;
                let result = if attack {
                    g.turn.step = Some(Step::DeclareAttackers);
                    let c = AttackersContext::new(
                        p,
                        vec![AttackerOptionContext {
                            creature: own,
                            creature_name: String::new(),
                            valid_targets: vec![AttackTarget::Player(q)],
                            must_attack: false,
                        }],
                    );
                    !ai.decide_attackers(&g, &c).is_empty()
                } else {
                    g.turn.active_player = q;
                    g.turn.step = Some(Step::DeclareBlockers);
                    let c = BlockersContext::new(
                        p,
                        vec![BlockerOptionContext {
                            attacker: foe.unwrap(),
                            attacker_name: String::new(),
                            valid_blockers: vec![(own, String::new())],
                            min_blockers: 1,
                        }],
                    );
                    !ai.decide_blockers(&g, &c).is_empty()
                };
                assert_eq!(result, expected == '1', "{profile:?} {line} with size {n}");
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 86 * PROFILES.len());
}

#[test]
fn defers_an_unused_land_but_reserves_fixed_mana_for_x() {
    let (mut g, p, _, mut ai) = setup();
    g.turn.turn_number = 5;
    let land = crate::deck(false)[0].clone();
    let id = g.create_object_from_definition(&land, p, Zone::Hand);
    g.create_object_from_definition(&creature("Scout", (1, 1)).build(), p, Zone::Battlefield);
    let play = LegalAction::PlayLand { land_id: id };
    let menu = PriorityContext::new(&g, p, vec![play.clone(), LegalAction::PassPriority]).unwrap();
    assert_eq!(ai.decide_priority(&g, &menu), LegalAction::PassPriority);
    g.turn.phase = Phase::NextMain;
    assert_eq!(ai.decide_priority(&g, &menu), play);
    for _ in 0..5 {
        g.create_object_from_definition(&land, p, Zone::Battlefield);
    }
    let spell = compile("Wave", "Mana cost: {X}{G}{G}\nType: Sorcery\nDraw X cards.");
    let source = g.create_object_from_definition(&spell, p, Zone::Hand);
    for _ in 0..8 {
        g.create_object_from_definition(&land, p, Zone::Library);
    }
    let mut menu = NumberContext::new(p, Some(source), 0, 100, "");
    menu.is_x_value = true;
    assert_eq!(ai.decide_number(&g, &menu), 3);
}

#[test]
fn aura_uses_its_compiled_enchant_filter() {
    let (mut g, p, q, mut ai) = setup();
    let buff = compile(
        "Wings",
        "Mana cost: {U}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature has flying.",
    );
    let id = g.create_object_from_definition(&buff, p, Zone::Hand);
    let foe =
        g.create_object_from_definition(&creature("Giant", (6, 6)).build(), q, Zone::Battlefield);
    let menu = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
    assert_eq!(ai.decide_priority(&g, &menu), LegalAction::PassPriority);
    let ally =
        g.create_object_from_definition(&creature("Scout", (2, 2)).build(), p, Zone::Battlefield);
    assert_eq!(ai.decide_priority(&g, &menu), cast(id));
    let c = TargetsContext::new(
        p,
        id,
        "",
        vec![TargetRequirementContext::single(
            "",
            vec![Target::Object(foe), Target::Object(ally)],
        )],
    );
    assert_eq!(ai.decide_targets(&g, &c), [Target::Object(ally)]);
}

#[path = "reference/spells.rs"]
mod spells;

#[test]
fn simulation_waits_for_main_two_and_leaves_the_real_game_alone() {
    use crate::finishers::tests::land;
    let (mut game, p, q, _) = setup();
    game.turn.priority_player = Some(p);
    game.turn.turn_number = 3;
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let source = game.create_object_from_definition(&forest, p, Zone::Battlefield);
    for who in [p, q] {
        game.create_object_from_definition(&forest, who, Zone::Library);
    }
    let unit = creature("New recruit", (3, 3)).mana_cost(mana(1)).build();
    let id = game.create_object_from_definition(&unit, p, Zone::Hand);
    let queue = crate::TriggerQueue::new();
    let cursor = ironsmith::PriorityLoopState::new(2);
    let stats = DeckStats::from_deck(&[forest, unit]);
    let mut memory = Memory::new(7);
    for (phase, expected) in [
        (Phase::FirstMain, LegalAction::PassPriority),
        (Phase::NextMain, cast(id)),
    ] {
        game.turn.phase = phase;
        let ctx =
            PriorityContext::new(&game, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        assert_eq!(
            pick(
                &game,
                &queue,
                &cursor,
                &ctx,
                &mut memory,
                stats,
                &mut [0; 3]
            )
            .map(|play| play.action),
            Some(expected),
            "{phase:?}"
        );
        assert!(!game.is_tapped(source));
        assert!(game.players[p.index()].hand.contains(&id));
        assert_eq!(game.battlefield.len(), 1);
        assert!(game.stack.is_empty());
    }
}

#[path = "reference/counters.rs"]
mod counter_tests;

#[path = "reference/special.rs"]
mod special_tests;

#[path = "reference/search.rs"]
mod search_tests;

#[path = "reference/strategy.rs"]
mod strategy_tests;

#[path = "reference/order.rs"]
mod order_tests;

#[path = "reference/library.rs"]
mod library_tests;

#[path = "reference/variable.rs"]
mod variable_tests;

#[path = "reference/lands.rs"]
mod land_tests;

#[path = "reference/team.rs"]
mod team_tests;

#[path = "reference/curve.rs"]
mod curve_tests;

#[path = "reference/plan.rs"]
mod plan_tests;

#[path = "reference/resources.rs"]
mod resources_tests;

#[path = "reference/protection.rs"]
mod protection_tests;

#[path = "reference/army.rs"]
mod army_tests;

#[path = "reference/sacrifice.rs"]
mod sacrifice_tests;

#[path = "reference/choice.rs"]
mod choice_tests;

#[path = "reference/replay.rs"]
mod replay_tests;

#[path = "reference/gate.rs"]
mod gate_tests;

#[path = "reference/power.rs"]
mod power_tests;

#[path = "reference/scroll.rs"]
mod scroll_tests;

#[path = "reference/buy.rs"]
mod buy_tests;

#[path = "reference/copy.rs"]
mod copy_tests;

#[path = "reference/token.rs"]
mod token_tests;

#[path = "reference/name.rs"]
mod name_tests;

#[path = "reference/riot.rs"]
mod riot_tests;

#[path = "reference/multi.rs"]
mod multi_tests;

#[path = "reference/tempo.rs"]
mod tempo_tests;

#[path = "reference/strip.rs"]
mod strip_tests;

#[path = "reference/imprint.rs"]
mod imprint_tests;

#[path = "reference/chain.rs"]
mod chain_tests;

#[path = "reference/flash.rs"]
mod flash_tests;

#[path = "reference/equip.rs"]
mod equip_tests;

#[path = "reference/aura.rs"]
mod aura_tests;

#[path = "reference/color.rs"]
mod color_tests;
#[path = "reference/color_and_name_choice.rs"]
mod color_and_name_choice_tests;

#[path = "reference/proliferate.rs"]
mod proliferate_tests;

#[path = "reference/intuition.rs"]
mod intuition_tests;

#[path = "reference/cage.rs"]
mod cage_tests;

#[path = "reference/donate.rs"]
mod donate_tests;

#[path = "reference/scarab.rs"]
mod scarab_tests;

#[path = "reference/fight.rs"]
mod fight_tests;

#[path = "reference/tutor.rs"]
mod tutor_tests;

#[path = "reference/arena.rs"]
mod arena_tests;

#[path = "reference/walker.rs"]
mod walker_tests;

#[path = "reference/blink.rs"]
mod blink_tests;

#[path = "reference/urgent.rs"]
mod urgent_tests;

#[path = "reference/defense.rs"]
mod defense_tests;

#[path = "reference/backlash.rs"]
mod backlash_tests;

#[path = "reference/loyalty.rs"]
mod loyalty_tests;

#[path = "reference/paired.rs"]
mod paired_tests;

#[path = "reference/danger.rs"]
mod danger_tests;

#[path = "reference/survival.rs"]
mod survival_tests;

#[path = "reference/jar.rs"]
mod jar_tests;

#[path = "reference/extended.rs"]
mod extended_tests;

#[path = "reference/shape.rs"]
mod shape_tests;

#[path = "reference/energy.rs"]
mod energy_tests;

#[path = "reference/granted.rs"]
mod granted_tests;

#[path = "reference/vat.rs"]
mod vat_tests;

#[path = "reference/lotus.rs"]
mod lotus_tests;

#[path = "reference/deep.rs"]
mod deep_tests;

#[path = "reference/duplicate.rs"]
mod duplicate_tests;

#[path = "reference/barrens.rs"]
mod barrens_tests;

#[path = "reference/nyx.rs"]
mod nyx_tests;

#[path = "reference/boost.rs"]
mod boost_tests;

#[path = "reference/wipe.rs"]
mod wipe_tests;

#[path = "reference/fog.rs"]
mod fog_tests;

#[path = "reference/cover.rs"]
mod cover_tests;

#[path = "reference/charm.rs"]
mod charm_tests;

#[path = "reference/trick.rs"]
mod trick_tests;

#[path = "reference/tribute.rs"]
mod tribute_tests;

#[path = "reference/wide.rs"]
mod wide_tests;

#[path = "reference/modes.rs"]
mod modes_tests;

#[path = "reference/maximum.rs"]
mod maximum_tests;

#[path = "reference/selector.rs"]
mod selector_tests;

#[path = "reference/distinct.rs"]
mod distinct_tests;

#[path = "reference/bids.rs"]
mod bids_tests;

#[path = "reference/trigger_number.rs"]
mod trigger_number_tests;

#[path = "reference/voting.rs"]
mod voting_tests;

#[path = "reference/secret_vote.rs"]
mod secret_vote_tests;

#[path = "reference/mixed.rs"]
mod mixed_tests;

#[path = "reference/sweep_number.rs"]
mod sweep_number_tests;

#[path = "reference/available.rs"]
mod available_tests;

#[path = "reference/product.rs"]
mod product_tests;

#[path = "reference/divide.rs"]
mod divide_tests;

#[path = "reference/weighted.rs"]
mod weighted_tests;

#[path = "reference/paw.rs"]
mod paw_tests;

#[path = "reference/arrange.rs"]
mod arrange_tests;

#[path = "reference/seat.rs"]
mod seat_tests;

#[path = "reference/ponder.rs"]
mod ponder_tests;

#[path = "reference/portent.rs"]
mod portent_tests;

#[path = "reference/tribe.rs"]
mod tribe_tests;

#[path = "reference/round.rs"]
mod round_tests;

#[path = "reference/gang.rs"]
mod gang_tests;

#[path = "reference/strike.rs"]
mod strike_tests;

#[path = "reference/cardtype.rs"]
mod cardtype_tests;

#[path = "reference/chance.rs"]
mod chance_tests;

#[path = "reference/counter_kind.rs"]
mod counter_kind_tests;

#[path = "reference/additional.rs"]
mod additional_tests;

#[path = "reference/counter_target.rs"]
mod counter_target_tests;

#[path = "reference/who.rs"]
mod who_tests;

#[path = "reference/earth.rs"]
mod earth_tests;

#[path = "reference/pile.rs"]
mod pile_tests;

#[path = "reference/sideboard.rs"]
mod sideboard_tests;

#[path = "reference/recur.rs"]
mod recur_tests;

#[path = "reference/stall.rs"]
mod stall_tests;

#[path = "reference/exert.rs"]
mod exert_tests;

#[path = "reference/rescue.rs"]
mod rescue_tests;

#[path = "reference/enlist.rs"]
mod enlist_tests;

#[path = "reference/payment.rs"]
mod payment_tests;

#[path = "reference/forage.rs"]
mod forage_tests;

#[path = "reference/defend.rs"]
mod defend_tests;

#[path = "reference/evidence.rs"]
mod evidence_tests;

#[path = "reference/trample.rs"]
mod trample_tests;

#[path = "reference/source.rs"]
mod source_tests;

#[path = "reference/siege.rs"]
mod siege_tests;

#[path = "reference/turnorder.rs"]
mod turnorder_tests;

#[path = "reference/toughness.rs"]
mod toughness_tests;

#[path = "reference/mixed_search.rs"]
mod mixed_search_tests;

#[path = "reference/exchange.rs"]
mod exchange_tests;

#[path = "reference/legend.rs"]
mod legend_tests;

#[path = "reference/control.rs"]
mod control_tests;

#[path = "reference/reserve.rs"]
mod reserve_tests;

#[path = "reference/take.rs"]
mod take_tests;

#[path = "reference/move.rs"]
mod move_tests;

#[path = "reference/dig.rs"]
mod dig_tests;

#[path = "reference/response.rs"]
mod response_tests;

#[path = "reference/evasion.rs"]
mod evasion_tests;

#[path = "reference/curse.rs"]
mod curse_tests;

#[path = "reference/balance.rs"]
mod balance_tests;

#[path = "reference/planar.rs"]
mod planar_tests;

#[path = "reference/manifest.rs"]
mod manifest_tests;

#[path = "reference/level.rs"]
mod level_tests;

#[path = "reference/discard.rs"]
mod discard_tests;

#[path = "reference/relations.rs"]
mod relations_tests;

#[path = "reference/merge.rs"]
mod merge_tests;

#[path = "reference/clone.rs"]
mod clone_tests;

#[path = "reference/attribute.rs"]
mod attribute_tests;

#[path = "reference/face.rs"]
mod face_tests;

#[path = "reference/ambush.rs"]
mod ambush_tests;

#[path = "reference/debuff.rs"]
mod debuff_tests;

#[path = "reference/consult.rs"]
mod consult_tests;

#[path = "reference/magnet.rs"]
mod magnet_tests;

#[path = "reference/variant.rs"]
mod variant_tests;

#[path = "reference/redirect.rs"]
mod redirect_tests;

#[path = "reference/activator.rs"]
mod activator_tests;

#[path = "reference/relay.rs"]
mod relay_tests;

#[path = "reference/transform.rs"]
mod transform_tests;

#[path = "reference/entrance.rs"]
mod entrance_tests;

#[path = "reference/reply.rs"]
mod reply_tests;

#[path = "reference/weave.rs"]
mod weave_tests;

#[path = "reference/reach.rs"]
mod reach_tests;

#[path = "reference/siphon.rs"]
mod siphon_tests;

#[path = "reference/volley.rs"]
mod volley_tests;

#[path = "reference/pageant.rs"]
mod pageant_tests;

#[path = "reference/glimpse.rs"]
mod glimpse_tests;

#[path = "reference/survey.rs"]
mod survey_tests;

#[path = "reference/bulwark.rs"]
mod bulwark_tests;

#[path = "reference/process.rs"]
mod process_tests;

#[path = "reference/demand.rs"]
mod demand_tests;

#[path = "reference/levy.rs"]
mod levy_tests;

#[path = "reference/culling.rs"]
mod culling_tests;

#[path = "reference/generic.rs"]
mod generic_tests;

#[path = "reference/pursuit.rs"]
mod pursuit_tests;

#[path = "reference/companion.rs"]
mod companion_tests;

#[path = "reference/pump.rs"]
mod pump_tests;

#[path = "reference/cost_gates.rs"]
mod cost_gates_tests;

#[path = "reference/sacrifice_preference.rs"]
mod sacrifice_preference_tests;

#[path = "reference/change_zone.rs"]
mod change_zone_tests;

#[path = "reference/damage_targets.rs"]
mod damage_targets_tests;

#[path = "reference/draw.rs"]
mod draw_tests;

#[path = "reference/tap.rs"]
mod tap_tests;

#[path = "reference/mana_ritual.rs"]
mod mana_ritual_tests;

#[path = "reference/attach.rs"]
mod attach_tests;

#[path = "reference/tokens.rs"]
mod tokens_tests;

#[path = "reference/counters_put.rs"]
mod counters_put_tests;

#[path = "reference/life.rs"]
mod life_tests;

#[path = "reference/animate.rs"]
mod animate_tests;

#[path = "reference/pump_all.rs"]
mod pump_all_tests;

#[path = "reference/combat_prediction.rs"]
mod combat_prediction_tests;

#[path = "reference/combat_attack_rules.rs"]
mod combat_attack_rules_tests;

#[path = "reference/combat_attack_triggers.rs"]
mod combat_attack_triggers_tests;

#[path = "reference/mana_payment_order.rs"]
mod mana_payment_order_tests;

#[path = "reference/copy_permanent.rs"]
mod copy_permanent_tests;

#[path = "reference/damage_logics.rs"]
mod damage_logics_tests;

#[path = "reference/effect.rs"]
mod effect_tests;

#[path = "reference/play_reveal.rs"]
mod play_reveal_tests;

#[path = "reference/untap.rs"]
mod untap_tests;

#[path = "reference/sacrifice_ai.rs"]
mod sacrifice_ai_tests;

#[path = "reference/destroy.rs"]
mod destroy_tests;

#[path = "reference/combat_blocks_and_ordering.rs"]
mod combat_blocks_and_ordering_tests;

#[path = "reference/required_blocks.rs"]
mod required_multi_blocks_tests;

#[path = "reference/permanent_cast.rs"]
mod permanent_cast_tests;

#[path = "reference/cast_punishers.rs"]
mod cast_punishers_tests;

#[path = "reference/counters_all.rs"]
mod counters_all_tests;

#[path = "reference/delayed_immediate.rs"]
mod delayed_immediate_tests;

#[path = "reference/choose_card.rs"]
mod choose_card_tests;

#[path = "reference/protect.rs"]
mod protect_tests;

#[path = "reference/dig_scry_surveil.rs"]
mod dig_scry_surveil_tests;

#[path = "reference/prevent_regenerate.rs"]
mod prevent_regenerate_tests;

#[path = "reference/aristocrat.rs"]
mod aristocrat_tests;

#[path = "reference/pump_specials.rs"]
mod pump_specials_tests;

#[path = "reference/change_zone_all.rs"]
mod change_zone_all_tests;

#[path = "reference/typed_cost_choices.rs"]
mod typed_cost_choices_tests;

#[path = "reference/choose_generic.rs"]
mod choose_generic_tests;

#[path = "reference/pongify_upgrade.rs"]
mod pongify_upgrade_tests;

#[path = "reference/power_damage.rs"]
mod power_damage_tests;

#[path = "reference/mill.rs"]
mod mill_tests;

#[path = "reference/discard_choice.rs"]
mod discard_choice_tests;

#[path = "reference/small_handlers.rs"]
mod small_handlers_tests;

#[path = "reference/chance_and_numbers.rs"]
mod chance_and_numbers_tests;

#[path = "reference/opening_lands_livingend.rs"]
mod opening_lands_livingend_tests;

#[path = "reference/replacement_choices.rs"]
mod replacement_choices_tests;

#[path = "reference/copy_spell.rs"]
mod copy_spell_tests;

#[path = "reference/name_and_cost_exceptions.rs"]
mod name_and_cost_exceptions_tests;

#[path = "reference/simulation_fidelity.rs"]
mod simulation_fidelity_tests;

#[path = "reference/handler_name_exceptions.rs"]
mod handler_name_exceptions_tests;

#[path = "reference/one_card_logics.rs"]
mod one_card_logics_tests;

#[path = "reference/combat_hints.rs"]
mod combat_effect_hints_tests;

#[path = "reference/counter_choice_pick.rs"]
mod counter_spell_choice_tests;

#[path = "reference/free_spell.rs"]
mod free_spell_and_land_order_tests;

#[path = "reference/non_stacking.rs"]
mod attach_non_stacking_tests;

#[path = "reference/discard_by_opponent.rs"]
mod discard_by_opponent_tests;

#[path = "reference/blight.rs"]
mod blight_handler_tests;

#[path = "reference/etb_prevented.rs"]
mod etb_prevented_tests;

#[path = "reference/anti_buffed.rs"]
mod anti_buffed_main1_tests;

#[path = "reference/gideon_weaver.rs"]
mod single_card_logics_gideon_spikeweaver_tests;
