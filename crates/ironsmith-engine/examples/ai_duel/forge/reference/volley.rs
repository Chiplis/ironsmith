// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn java_each_damage() {
    siphon_tests::check(
        include_str!("volley.txt"),
        &[
            "Each creature deals damage to itself equal to its power.",
            "Each creature you control deals damage equal to its power to target player.",
            "Each creature you control deals 1 damage to target opponent.",
            "Each creature you control deals damage equal to its power to target creature you don't control.",
            "Each creature deals 2 damage to its controller.",
        ],
        false,
    )
}
