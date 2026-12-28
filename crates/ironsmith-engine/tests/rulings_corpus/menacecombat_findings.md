# Combat requirements

## Goad designation and later entrants

Wave 12b reported a goaded creature after Maximum Carnage chapter I (41363) and Kardur's entry. These effects impose combat requirements without granting the goaded designation. A goaded-creature filter should exclude that creature. The Maximum Carnage test checks the designation directly. Other tests independently check the required attack choices, exemptions and newly arriving creatures.

In `src/effects/combat/goad.rs`, `spelled_out_requirement` is treated as display information. Execution calls `add_goad_effect` for each object present. `GameState::is_goaded` then finds the source through `active_goaders_for`, and `src/filter/subject.rs` uses this result when matching goaded creatures. The same snapshot implementation may also miss later arrivals (35968, 41366). Goblin Diplomats (27611) separately failed a late-arrival test. Its revised control puts a creature with haste onto the battlefield via an effect after resolution, alongside an earlier creature subject to the requirement.

## Territorial Hellkite

With no earlier attack by this creature, the beginning-of-combat ability raised an unresolvable tagged-player error in 66160–66164. Ruling 66161 permits any opponent when the Hellkite attacked nobody last combat. In `src/effects/context.rs`, the prior-combat tag is only inserted if the source has an attack record. The grammar in `ironsmith-compiler-grammar/src/grammar/choices.rs` excludes that tag from the opponents, and the generic lookup in `src/effects/helpers.rs` errors on the missing value. This specific exclusion needs an empty set when no player was attacked. The revised tests give the Hellkite an earlier attack against B to force C as the only eligible opponent. Case 66161 then records a combat without attackers and checks that the ability resolves again.
