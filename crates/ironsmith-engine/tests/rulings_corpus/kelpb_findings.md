### Independent checks, wave 23e

- 39859, Lukka, Bound to Ruin. The ordinary activation path fails to retrieve the activation-time power for a legal division. The sole friendly creature has power 2, each of two distinct opposing creatures should take 1. The error reports a missing announced sample before resolution.
- 39974, Lurebound Scarecrow. The test inserts the creature directly onto the battlefield to model a copy that never chose a color. The state-trigger check produces a sacrifice trigger despite an undefined choice. The fixture now explicitly checks for the missing color.
- 40272, Magma Burst. The target-assignment validator accepted the same player twice when kicked. The fixture now resolves a positive control with distinct players before checking duplicate rejection. This concerns target validation, not a confirmed end-to-end casting failure.

Ludevic comparisons were case-sensitive despite name normalization. Magar's display placeholder is treated as nameless by the filter. The Luminate Primordial fixture previously selected all optional targets by default. These six rows need reruns.
