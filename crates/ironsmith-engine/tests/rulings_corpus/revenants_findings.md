Wave 14e observations

- 2927, 2929, 2930, 2931 Arcane Artisan rejected a single legal player target before resolution. The catalog activation declares one choice but contains repeated target-only effects for the same player. This blocks all four exiling scenarios and does not demonstrate four separate exile defects.
- 15173 and 15177 Dance of Many left both token copies in play when the second enchantment left. Only the copy linked to the first enchantment should remain. The second-token check failed even with the first enchantment already gone.
- 31242, 31243, 31245, 31247 Hofri Ghostforge created the expected Spirit tokens but the card linked to the departed token remained in exile. A distinct setup error in 31244 counted the departing Clone in exile and is corrected separately.
- 2845 Araumi left two of three mana after requesting X=2 on encore costing {X}{1}. Check whether the granted ability offers a choice of X before testing token characteristics.

Retest 9261 and 11941 with explicit legend-rule choices. The generic SBA routine skips those decisions. 48964 now counts surviving Triniform copies separately from their three Golem death tokens.
