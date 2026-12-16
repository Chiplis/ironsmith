// SPDX-License-Identifier: GPL-3.0-or-later
#[test]
fn java_duplicate_search() {
    super::plan_tests::check(include_str!("duplicate.txt"), 5, 16);
}
