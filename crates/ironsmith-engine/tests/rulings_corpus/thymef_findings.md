### Remaining candidates from wave 27f

- **75194, Wild-Magic Sorcerer.** Cascade placed a second entry on the stack that failed the strict lower mana value check. Divination (3) permits Valki (2) but excludes Tibalt (7). Treasure Cruise (8) permits both. Revised diagnostics print the resulting spell and verify the initiating spell's mana value. Check the cast choices after the initial exile filter.
- **76611, Zaffai.** The 4/4 Elemental appeared, but the only opponent remained at 20 after Enter the Infinite (12) instead of dropping to 10. Brilliant Plan (5) is the no-damage control. The compiled payload includes a random-opponent damage instruction. This is an Oracle behavior check alongside a printed-name correction.
- **76672, Zealot il-Vec.** The opponent took one combat damage where zero was expected after choosing Zealot's ping. Cho-Manno prevents the ping in one branch. The compiled conditional checks whether the event happened. Check that choosing the action suffices even if damage is prevented. The diagnostic now identifies which branch failed.
- **80820, Éowyn.** The red damage source still marked one damage after a creature made red on the battlefield was exiled. The blue control should take one. The ability references the tagged exiled object's colors. Check whether this reads the new object instead of its last battlefield colors.

### Rerun after fixture corrections

75298 now sets summoning sickness explicitly and removes untaxed planeswalker defenders after their abilities resolve. 75312 uses the separate commander action menu. 76667/76668/76670/76671 now count Hydra tokens, excluding Zaxara herself. 76739/76744 explicitly choose to reveal for miracle. 76744 is a cross-reference sharing the squad/miracle case. 77006 selects Stinkweed Imp by source name in the replacement menu. These nine results should be re-evaluated before attribution.
