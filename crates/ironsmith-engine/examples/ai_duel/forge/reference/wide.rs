// SPDX-License-Identifier: GPL-3.0-or-later
#[test]
fn java_five_distinct_spells() {
    super::plan_tests::check(include_str!("wide.txt"), 5, 8);
}
