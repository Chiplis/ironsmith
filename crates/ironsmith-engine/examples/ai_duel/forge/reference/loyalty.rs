// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn army(g: &mut GameState, p: PlayerId, z: Zone, pattern: &str) -> Vec<ObjectId> {
    pattern
        .bytes()
        .filter(|&c| c != b'-')
        .map(|c| {
            let mv = match c {
                b'1'..=b'9' => c - b'0',
                b'Z' => 0,
                b'B' => 5,
                _ => 2,
            };
            let n = match c {
                b'1'..=b'9' => i32::from(mv),
                b'B' => 2,
                b'Z' => 1,
                b'L' => 6,
                b'O' => 0,
                _ => 3,
            };
            let mut b =
                creature("Unit", (n, n)).mana_cost(ironsmith::ManaCost::from_generic(mv as _));
            if !matches!(c, b'Z' | b'C') {
                b = b.color_indicator(ironsmith::ColorSet::WHITE);
            }
            b = match c {
                b'D' => b.subtypes(vec![ironsmith::Subtype::Dragon]),
                b'I' => b.indestructible(),
                b'F' => b.flying(),
                _ => b,
            };
            g.create_object_from_definition(&b.build(), p, z)
        })
        .collect()
}

#[test]
fn java_loyalty_costs_and_activations() {
    let walker = |rule: &str| {
        compile(
            "Guide",
            &format!("Mana cost: {{8}}\nType: Planeswalker\nLoyalty: 7\n{rule}"),
        )
    };
    let ugin = walker(
        "+2: Guide deals 3 damage to any target.\n−X: Exile each permanent with mana value X or less that's one or more colors.",
    );
    let sorin = walker(
        "−X: Return target creature card with mana value X from your graveyard to the battlefield. That creature is a Vampire in addition to its other types.",
    );
    let gideon = walker(
        "+1: Up to one other target creature you control gains your choice of vigilance, lifelink, or indestructible until end of turn.",
    );
    let sarkhan = walker(
        "0: Reveal the top card of your library and put it into your hand. Guide deals damage to itself equal to that card's mana value.\n−2: Target creature's controller sacrifices it, then that player creates a 5/5 red Dragon creature token with flying.\n−4: Each Dragon creature you control deals damage equal to its power to target player or planeswalker.",
    );
    let mut count = 0;
    let mut errors = vec![];
    for line in include_str!("loyalty.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let wipe = f[0] == "U";
        let loyalty = f[if wipe { 4 } else { 2 }].parse::<u32>().unwrap();
        let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
        let [p, q, r] = [0, 1, 2].map(PlayerId::from_index);
        g.turn.turn_number = 7;
        g.turn.active_player = p;
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        let mine = army(&mut g, p, Zone::Battlefield, f[1]);
        let grave = if wipe {
            army(&mut g, q, Zone::Battlefield, f[2]);
            army(&mut g, r, Zone::Battlefield, f[3]);
            vec![]
        } else {
            g.players[q.index()].life = loyalty as i32;
            army(&mut g, p, Zone::Graveyard, f[1])
        };
        let check: Vec<_> = if wipe {
            vec![(&ugin, 1, 5)]
        } else {
            vec![
                (&sorin, 0, 3),
                (&gideon, 0, 5),
                (&sarkhan, 1, 6),
                (&sarkhan, 0, 7),
                (&sarkhan, 2, 8),
            ]
        };
        for (def, index, column) in check {
            // Each reference method receives a single ability. Ignore
            // unavailable fixed loyalty costs, which the engine excludes.
            if !wipe && ((column == 6 && loyalty < 2) || (column == 8 && loyalty < 4)) {
                continue;
            }
            count += 1;
            let mut g = g.clone();
            let id = g.create_object_from_definition(def, p, Zone::Battlefield);
            set_loyalty(&mut g, id, loyalty);
            let mut ai = ForgeController::new(7);
            let action = LegalAction::ActivateAbility {
                source: id,
                ability_index: index,
            };
            let ctx = PriorityContext::new(&g, p, vec![action.clone(), LegalAction::PassPriority])
                .unwrap();
            let play = ai.decide_priority(&g, &ctx) == action;
            let x = |ai: &mut ForgeController| {
                let mut c = NumberContext::new(p, Some(id), 0, loyalty, "");
                c.is_x_value = true;
                ai.decide_number(&g, &c) as i32
            };
            let got = if wipe {
                if play { x(&mut ai) } else { -1 }
            } else if column >= 7 {
                i32::from(play)
            } else if !play {
                // Column 5 records consider() alone. Without a target the
                // full path passes (GideonWeaverReference), so a pass with
                // no ally to target matches its empty target.
                if column == 5 {
                    if mine.is_empty() { -1 } else { -2 }
                } else {
                    -1
                }
            } else {
                if column == 3 {
                    let amount = x(&mut ai);
                    if amount != f[4].parse::<i32>().unwrap() {
                        errors.push(format!("{line} X {amount}"))
                    }
                }
                let choices = if column == 3 { &grave } else { &mine };
                let legal = choices.iter().copied().map(Target::Object).collect();
                let mut req = TargetRequirementContext::single("", legal);
                if column == 5 {
                    req.min_targets = 0;
                }
                let prompt = TargetsContext::new(p, id, "", vec![req]);
                match ai.decide_targets(&g, &prompt).as_slice() {
                    [Target::Object(id)] => choices.iter().position(|v| v == id).unwrap() as i32,
                    [] if column == 5 => -1,
                    _ => -2,
                }
            };
            if got != f[column].parse::<i32>().unwrap() {
                errors.push(format!("{line} #{column} got {got}"));
            }
        }
    }
    assert_eq!(count, 2448);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(16)]
    );
}
