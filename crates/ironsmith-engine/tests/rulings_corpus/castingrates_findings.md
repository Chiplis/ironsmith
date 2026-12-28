### Casting cost checks (wave18a)

- 31123. Hinata applies two generic discounts for the same chosen creature twice, producing {3}{U} instead of {4}{U}. In decision/mana.rs, unrestricted per-target adjustments use the raw chosen target count, while object-filtered counts deduplicate. Added a distinct-target control.
- 22327. Ezzaroot Channeler leaves a {4}{U} creature unchanged after gaining then losing two life. Expected {2}{U}. The baked card places GrantNextSpellCostReductionEffect in spell_effect and lacks the ongoing static discount. The pre-gain quote and net life are checked separately.
- 29560. Hagra Mauling remains {2}{B}{B} in a three-player test expecting {1}{B}{B}. The baked CountComparison tests zero matching basics across opponents. A basic held by one opponent must leave the discount when the other opponent has none.
- 37397. Kopala leaves a five-generic quote unchanged instead of adding two for two opposing Merfolk targets. Revised the activation quote to use an artifact on the battlefield and distinguish spell from activation failures. Quotes exercise the cost routine independently of casting legality.

Wave 18c still reproduces these four discrepancies. Kopala's spell tax control passed, but the activation quote remained at five. The additional failures for 7921, 11021 and 19703 came from a distinct-target control that incorrectly counted an unrelated Merfolk as a second copy of the taxed creature. Corrected the expected quote to apply the adjustment once.
