// SPDX-License-Identifier: GPL-3.0-or-later
#[test]
fn java_deep_search() {
    super::plan_tests::check(include_str!("deep.txt"), 4, 16);
}
