# Terrains, wave 11a

Three failures among 104 cases. Spawn of Thraxes (61228) lacked a real entry event and now resolves as a permanent before its trigger is collected. Two discrepancies remain for review.

* **13204, Convincing Mirage.** The artifact land initially produced red and colorless. After becoming an Island it lost its former subtypes, but activating the resulting mana abilities on separate game clones yielded blue and colorless. Only blue should remain. Inspect removal of printed abilities when a basic land type replaces existing types.
* **18771, Dryad Arbor.** With flash added to the definition, an unused land play and priority, the player could not play it during their own beginning of combat. The normal version was correctly refused. The added main-phase control awaits rerun. The timing check in special_actions.rs uses next_play_timing_allows, which immediately returns false without temporary grants. This narrows the finding to flash on the object itself. The test does not establish what happens with temporary permissions.
