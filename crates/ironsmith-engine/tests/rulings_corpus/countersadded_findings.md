## Counter findings from wave 15e

- **52096 Rasputin Dreamweaver.** Adding five dream counters worked, but adding four more produced nine instead of seven. Check enforcement of the permanent's counter limit during placement.
- **14866 Cursed Wombat.** The first granted trigger added its counter. After replacing the Wombat in the same turn, another placement produced zero triggers instead of one. Check whether the once-per-turn limit is keyed to the recipient alone or also to the source granting the ability.
- **31307 Hollowmurk Siege** had two raw triggers for an entry with two counters. The revised test checks the once-per-turn limit on the actual stack. **64826 Symmetry Matrix** missed a trigger expected for equal stats after a static toughness bonus and entry counter. Both need a rerun with normal spell entry.

Five Pelt Collector, Sharp-Eyed Rookie and Sigil Captain cases failed before their assertions because the entry event lacked a completed destination snapshot. They now resolve the entering creature through the stack. These failures do not establish a card behavior discrepancy.
