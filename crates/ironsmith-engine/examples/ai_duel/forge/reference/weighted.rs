// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use simulation::announcement::next_modes;
#[test]
fn java_weighted_search_order() {
    let mut seen = 0;
    for line in include_str!("weighted.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let choices = (0..n(0))
            .map(|i| {
                SelectableOption::new(i, "")
                    .with_point_cost((i + 1) as u32)
                    .with_repeatability(n(3) == 1, None)
            })
            .collect();
        let c = SelectOptionsContext::new(PlayerId::from_index(0), None, "", choices, n(1), n(2));
        let mut previous: Option<Vec<usize>> = None;
        for selected in f[4].split(',') {
            let modes = next_modes(&c, previous.as_deref())
                .unwrap_or_else(|| panic!("{line} after {previous:?}"));
            assert_eq!(
                modes,
                selected
                    .bytes()
                    .map(|i| usize::from(i - b'0'))
                    .collect::<Vec<_>>(),
                "{line}"
            );
            previous = Some(modes);
            seen += 1;
        }
        assert_eq!(next_modes(&c, previous.as_deref()), None, "{line}");
    }
    assert_eq!(seen, 1687);
}
