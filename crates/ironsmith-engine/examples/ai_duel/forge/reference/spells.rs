// SPDX-License-Identifier: GPL-3.0-or-later
// Each Java ability is paired with independently compiled rules text. The
// production controller only receives the compilation and the legal menu.
use super::*;
use ironsmith::game_loop::extract_target_requirements_from_program_with_modes;

const TEXT: [&str; 53] = [
    "Example deals 3 damage to any target.",
    "Destroy target creature.",
    "Target player draws two cards.",
    "Draw two cards.",
    "Target player mills three cards.",
    "Target player discards two cards.",
    "Target player gains 3 life.",
    "Target player loses 3 life.",
    "Scry 2.",
    "Surveil 2.",
    "Destroy all creatures.",
    "Example deals 3 damage to each creature.",
    "Exile target creature.",
    "Return target creature to its owner's hand.",
    "Target creature gets +3/+3 until end of turn.",
    "Tap target creature.",
    "Untap target creature.",
    "Put a +1/+1 counter on target creature.",
    "Put two -1/-1 counters on target creature.",
    "Target creature gets -3/-3 until end of turn.",
    "Target creature gets -3/-0 until end of turn.",
    "Creatures you control get +2/+2 until end of turn.",
    "All creatures get -2/-2 until end of turn.",
    "Gain control of target creature.",
    "Target player sacrifices a creature.",
    "Prevent all combat damage that would be dealt this turn.",
    "Regenerate target creature.",
    "Target player takes an extra turn after this one.",
    "Target player gets two poison counters.",
    "Exchange life totals with target opponent.",
    "Tap all creatures your opponents control.",
    "Untap all creatures you control.",
    "Mill three cards.",
    "Proliferate.",
    "You control target player during that player's next turn.",
    "You win the game.",
    "Target player loses the game.",
    "Put target creature on top of its owner's library.",
    "Goad target creature.",
    "Destroy all creatures your opponents control.",
    "Target creature gains flying until end of turn.",
    "Target creature gains indestructible until end of turn.",
    "Target creature gains haste until end of turn.",
    "Put a +1/+1 counter on each creature you control.",
    "Target creature phases out.",
    "Add {R}{R}{R}.",
    "Target player discards their hand.",
    "Target player's life total becomes 10.",
    "Exile all creatures.",
    "Remove a +1/+1 counter from target creature.",
    "Prevent the next 3 damage that would be dealt to any target this turn.",
    "Example deals 3 damage to each player.",
    // SpellReference uses ChangeValid and an explicit hand destination.
    // DigEffect reveals the picked card before putting it into hand.
    "Look at the top three cards of your library. Reveal a card from among them and put it into your hand. Put the rest on the bottom of your library in any order.",
];

#[test]
fn java_spell_decisions() {
    check("spells", &TEXT, include_str!("spells.txt"));
}
pub(super) fn check(group: &str, text: &[&str], rows: &str) {
    // The Java probe changes only the source type between the two speeds.
    // Compile each action once, then change the same piece of card metadata.
    let mut spells = std::collections::HashMap::new();
    let unit = |size| creature("Probe", (size, size)).mana_cost(mana(3)).build();
    let filler = unit(2);
    // The board, hands and libraries are independent of the spell under test.
    // Keep one pristine template per setup. Both the engine and the AI get
    // isolated state, including a fresh Java random stream for each probe.
    let mut templates = std::collections::HashMap::new();
    let mut cases = 0;
    let mut failures = vec![Vec::new(); text.len()];
    // ScopeReference writes only differences from the default decisions.
    // Reuse card definitions and pristine templates across all four profiles.
    let mut profiles = 0;
    for (profile, name) in [
        (Profile::Default, "Default"),
        (Profile::Cautious, "Cautious"),
        (Profile::Experimental, "Experimental"),
        (Profile::Reckless, "Reckless"),
    ] {
        let mut overrides = std::collections::BTreeMap::new();
        let mut active = false;
        for line in include_str!("scope.txt").lines() {
            let fields: Vec<_> = line.split_whitespace().collect();
            if let Ok(i) = fields[0].parse::<usize>() {
                if active {
                    assert!(overrides.insert(i, (fields[1], fields[2])).is_none());
                }
            } else {
                active = fields[0] == group && fields[1] == name;
                if active {
                    assert_eq!(fields[2].parse::<usize>().unwrap(), text.len() * 50);
                    profiles += 1;
                }
            }
        }
        for (row, line) in rows.lines().enumerate() {
            let fields: Vec<_> = line.split_whitespace().collect();
            let [
                seed,
                kind,
                phase,
                hand,
                foe_hand,
                deck,
                foe_deck,
                life,
                foe_life,
                size,
            ] = std::array::from_fn(|i| fields[i].parse::<usize>().unwrap());
            let (mut g, p, q, a, b) = templates
                .entry([hand, foe_hand, deck, foe_deck, life, foe_life, size])
                .or_insert_with(|| {
                    let (mut g, p, q, _) = setup();
                    g.players[p.index()].life = life as i32;
                    g.players[q.index()].life = foe_life as i32;
                    for (owner, zone, num) in [
                        (p, Zone::Hand, hand - 1),
                        (q, Zone::Hand, foe_hand),
                        (p, Zone::Library, deck),
                        (q, Zone::Library, foe_deck),
                    ] {
                        for _ in 0..num {
                            g.create_object_from_definition(&filler, owner, zone);
                        }
                    }
                    let a = g.create_object_from_definition(&filler, p, Zone::Battlefield);
                    g.remove_summoning_sickness(a);
                    let b = (size > 0).then(|| {
                        let id = g.create_object_from_definition(
                            &unit(size as i32),
                            q,
                            Zone::Battlefield,
                        );
                        g.remove_summoning_sickness(id);
                        id
                    });
                    (g, p, q, a, b)
                })
                .clone();
            let mut ai = Agent::new([Seat::Forge(profile); 2], seed as u64, false);
            g.turn.turn_number = 5;
            g.turn.active_player = if phase < 2 { p } else { q };
            (g.turn.phase, g.turn.step) = match phase {
                0 | 2 => (Phase::FirstMain, None),
                1 => (Phase::NextMain, None),
                3 => (Phase::Combat, Some(Step::BeginCombat)),
                4 => (Phase::Ending, Some(Step::End)),
                _ => panic!("{line}"),
            };
            let spell = spells.entry(kind).or_insert_with(|| {
                let line = text[kind];
                ironsmith_compiler_runtime::compile_to_runtime_definition(
                    "Example",
                    &format!("Mana cost: {{1}}\nType: Sorcery\n{line}"),
                    false,
                )
                .unwrap_or_else(|err| panic!("{line}: {err:?}"))
            });
            spell.card.card_types = vec![if phase < 2 {
                CardType::Sorcery
            } else {
                CardType::Instant
            }];
            let id = g.create_object_from_definition(spell, p, Zone::Hand);
            let choice =
                PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
            let play = ai.decide_priority(&g, &choice) == cast(id);
            let (decision, target) = overrides.remove(&row).unwrap_or((fields[10], fields[11]));
            let wanted = decision == "cast";
            // Blight's creature is chosen on resolution, not targeted
            // (CR 701.68), so casting it announces nothing.
            let target = if text[kind].starts_with("Blight ") {
                "-"
            } else {
                target
            };
            let selected = if play {
                let program = g.object(id).unwrap().spell_effect.as_ref().unwrap();
                let reqs = extract_target_requirements_from_program_with_modes(
                    &g,
                    program,
                    p,
                    Some(id),
                    None,
                );
                if let [req] = reqs.as_slice() {
                    let menu = TargetsContext::new(
                        p,
                        id,
                        "",
                        vec![TargetRequirementContext::single(
                            "",
                            req.legal_targets.clone(),
                        )],
                    );
                    match ai.decide_targets(&g, &menu).as_slice() {
                        [Target::Object(x)] if *x == a => "ally",
                        [Target::Object(x)] if Some(*x) == b => "enemy",
                        [Target::Player(x)] if *x == p => "self",
                        [Target::Player(x)] if *x == q => "foe",
                        other => panic!("{line}: {other:?}"),
                    }
                } else {
                    assert!(reqs.is_empty());
                    "-"
                }
            } else {
                "-"
            };
            if wanted != play || selected != target {
                failures[kind].push(format!(
                    "{name} {row} {line} expected {decision} {target} => {play} {selected}"
                ));
            }
            cases += 1;
        }
        assert!(overrides.is_empty());
    }
    let mut missing = 0;
    for (i, mismatches) in failures.iter().enumerate() {
        if !mismatches.is_empty() {
            eprintln!(
                "{} [{}] {} mismatches\n{}",
                text[i],
                i,
                mismatches.len(),
                mismatches.join("\n")
            );
            missing += mismatches.len();
        }
    }
    assert_eq!(profiles, 4);
    assert_eq!(cases, 4 * 50 * text.len());
    assert_eq!(missing, 0);
}
