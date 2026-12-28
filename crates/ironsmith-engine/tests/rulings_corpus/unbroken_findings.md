Wave 14c resolution checks

- 44477 Nantuko Cultivator produced four cards in hand instead of two when offered two lands and instructed to discard both. Check discard/draw quantities before diagnosing priority passing.
- 1198 Agonizing Remorse failed to exile the sole nonland in hand with an empty graveyard. The fixture now explicitly prefers the nonland.
- 52478 Reap the Past returned zero of four cards with X=2. The fixture now also records X on the stack object. 53738 Revival Experiment returned one of four distinct permanent types. The chooser now takes all offered options.
- 1957 and 34230 could have silently selected a singleton. Added a second eligible creature. 3613 paid life but lacked flying and 75069 reported a missing triggering event. Both now use actual attack or entry events.

These are outcome failures during resolution. None demonstrates an incorrect priority window. Rerun the revised fixtures before counting defects.
