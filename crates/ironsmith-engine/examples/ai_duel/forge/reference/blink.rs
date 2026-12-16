// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ironsmith::object::CounterType as Counter;
#[test]
fn java_blink_reloads_and_counters() {
    let spells=["Sorcery","Instant"].map(|ty|compile("Reset",&format!("Mana cost: {{2}}\nType: {ty}\nExile target permanent you control, then return it to the battlefield under its owner's control.")));
    let walker = compile("Guide", "Mana cost: {3}\nType: Planeswalker\nLoyalty: 3");
    let large = creature("Big", (5, 5)).mana_cost(mana(5)).build();
    let small = creature("Fast", (3, 3)).haste().mana_cost(mana(3)).build();
    let mut errors = vec![];
    let mut count = 0;
    for line in include_str!("blink.txt").lines() {
        count += 1;
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, _) = setup();
        let mut ai = ForgeController::new(f[4].parse().unwrap());
        ai.set_seat(
            p,
            PROFILES
                .iter()
                .find(|(v, _)| format!("{v:?}") == f[0])
                .unwrap()
                .0,
            &[],
        );
        let mut board = vec![];
        for ch in f[2].bytes().filter(|&b| b != b'-') {
            let def = match ch {
                b'1'..=b'3' => &walker,
                b'A' => &large,
                _ => &small,
            };
            let id = g.create_object_from_definition(def, p, Zone::Battlefield);
            match ch {
                b'1'..=b'3' => {
                    set_loyalty(&mut g, id, (ch - b'0').into());
                }
                b'A' | b'B' => {
                    g.add_counters(id, Counter::MinusOneMinusOne, 1);
                }
                b'C' => {
                    g.add_counters(id, Counter::PlusOnePlusOne, 1);
                }
                _ => (),
            }
            board.push(id);
        }
        let window = f[3].parse::<usize>().unwrap();
        g.turn.turn_number = 8;
        g.turn.active_player = if window <= 1 { p } else { q };
        (g.turn.phase, g.turn.step) = match window {
            0 => (Phase::FirstMain, None),
            1 | 2 => (Phase::NextMain, None),
            3 => (Phase::Ending, Some(Step::End)),
            _ => (Phase::Beginning, Some(Step::Upkeep)),
        };
        let id =
            g.create_object_from_definition(&spells[f[1].parse::<usize>().unwrap()], p, Zone::Hand);
        if count == 1 {
            assert_eq!(
                Plan::current(&g, id, &Memory::new(7)).strategy,
                special::Sequence::Blink
            );
        }
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let got = if ai.decide_priority(&g, &ctx) == cast(id) {
            let legal = board.iter().copied().map(Target::Object).collect();
            let prompt =
                TargetsContext::new(p, id, "", vec![TargetRequirementContext::single("", legal)]);
            match ai.decide_targets(&g, &prompt).as_slice() {
                [Target::Object(id)] => board.iter().position(|v| v == id).unwrap() as i32,
                _ => -2,
            }
        } else {
            -1
        };
        if got != f[5].parse::<i32>().unwrap() {
            errors.push(format!("{line} got {got}"));
        }
    }
    assert_eq!(count, 2744);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(15)]
    );
}
