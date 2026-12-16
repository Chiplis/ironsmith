// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_coin_and_dice() {
    let (g, p, _, _) = setup();
    let mut cases = 0;
    for line in include_str!("chance.txt").lines() {
        let [seed, size, win, heads, ignore, swap, pt, call]: [usize; 8] = line
            .split_whitespace()
            .map(|t| t.parse().unwrap())
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let mut memory = Memory::new(seed as u64);
        let mut choose = |labels: Vec<String>| {
            let menu = SelectOptionsContext::new(
                p,
                None,
                "",
                labels
                    .iter()
                    .enumerate()
                    .map(|(i, t)| SelectableOption::new(2 * i + 7, t))
                    .collect(),
                1,
                1,
            );
            let selection = options(&g, &menu, &mut memory).unwrap();
            labels
                .iter()
                .enumerate()
                .position(|(i, _)| selection == [2 * i + 7])
                .unwrap()
        };
        let flips = [seed & 1, (seed >> 1) & 1];
        let index = choose(
            flips
                .map(|n| format!("Keep Tails ({})", if n == 1 { "win" } else { "loss" }))
                .to_vec(),
        );
        assert_eq!(flips[index], win, "{line}");
        assert_eq!(
            choose(vec![
                "Keep Tails (no winner or loser)".into(),
                "Keep Heads (no winner or loser)".into()
            ]),
            heads,
            "{line}"
        );
        assert_eq!(
            choose(
                (1..=size)
                    .map(|i| format!("Ignore die {i} (rolled {i})"))
                    .collect()
            ),
            ignore,
            "{line}"
        );
        assert_eq!(
            choose(
                (1..=size)
                    .map(|i| format!("Die {i} (result {i})"))
                    .collect()
            ),
            swap,
            "{line}"
        );
        assert_eq!(
            choose(vec![
                "Exchange with base power".into(),
                "Exchange with base toughness".into()
            ]),
            pt,
            "{line}"
        );
        assert_eq!(choose(vec!["Tails".into(), "Heads".into()]), call, "{line}");
        cases += 1;
    }
    assert_eq!(cases, 2304);
}
