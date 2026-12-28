# Wave 25d independent review

* **6459 Bismuth Mindrender.** Casting Bone Splinters for life is legal when Mindrender itself can be sacrificed. After Mindrender leaves in response, the additional sacrifice is impossible. The engine surfaced a spell-sacrifice execution error during resolution. It should finish without casting the card or charging life in this branch.
* **6690, 6695, 6696 Blaster Hulk.** The initial attack trigger had no targets, as expected. Paying eight energy produced a reflexive trigger with the two chosen targets. The creature assigned seven damage took zero even in the all-legal control. Added an explicit check of the announced 1/7 allocation before resolution to distinguish lost distribution data from damage execution.

The remaining reports need a corrected rerun. Replaced manual targeting for Blacksmith's Talent and Prey Upon, supplied a legend-rule choice for Blade of Selves, probed copied mana value via Engineered Explosives, recorded the energy-removal event, put counters via an effect for Blightbeetle, and used an actual Blinkmoth Nexus activation to avoid indexing the mana ability.
