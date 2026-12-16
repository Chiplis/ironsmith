// SPDX-License-Identifier: GPL-3.0-or-later
#[test]
fn java_seven_turn_interaction() {
    super::curve_tests::check_turns(include_str!("tempo.txt"), true, 224);
}
