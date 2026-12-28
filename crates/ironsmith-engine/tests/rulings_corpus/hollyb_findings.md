## Graf Rats, row 28223

Resolving the beginning-of-combat trigger panicked at
`src/events/zones/zone_change.rs:218` in wave 23c. Graf Rats and Midnight
Scavengers were on the battlefield with Chittering Host registered. This
reproduces the same out-of-bounds access as Mishra in [the separate attack
tests](laurela_findings.md). The event splitter can iterate over more
snapshots than destination objects. Its positional fallback checks that
two lists have equal lengths but assumes the index is valid in both.
The panic prevented the test from reaching the later power and menace checks.
