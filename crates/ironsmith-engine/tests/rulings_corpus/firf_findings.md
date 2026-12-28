## Suspected engine failures to recheck

- **23665 Filigree Racer.** After paying energy and granting jump-start to Fireblast, no cast action appeared with two Mountains and a Forest in hand to discard. Added a printed-mana control to separate missing jump-start permission from failure to combine jump-start with Fireblast’s alternate cost.
- **23728 Finale of Promise.** At X=10 the stack had one entry instead of Arc Lightning and two copies. The original divided 1 and 2 damage. This blocks inspecting the copies’ allocations. Added X=9 as the no-copy control.
- **23992 Firesong and Sunspeaker.** Justice Strike made Vampire Nighthawk damage itself. The player gained 2 life, yet no damage trigger was queued. Added Revitalize as a direct life-gain control. The matcher in `src/triggers/life_damage/you_gain_life.rs` checks the source of life gain against the spell filter. Here the lifelink creature supplies that source, while the white spell instructed it to deal damage.
- **24315 Flay Essence.** The target had two +1/+1 counters, three charge counters, and one flying counter. Life stayed at 20 instead of 26. Added an explicit check that the creature reached exile and a zero-counter control. Check pre-exile counter lookup.

## Fixture corrections

- **23715, 23718.** Finale of Devastation searched only the library by default. The chooser now selects both permitted zones before selecting Elvish Visionary.
- **23876.** Fire Servant doubled Shock against a player and creature. Jace already had three loyalty before the fixture added six. Compare the actual decrease with four.
- **23976.** Fires of Mount Doom now enters normally to supply its triggering event before control changes.
- **24028.** Supplied a smaller legal target for the Angel’s granted activation. Two 4/4 Angels could not legally target each other.
- **24087, 24088.** Flame Fusillade now uses an actual creature entry and verifies summoning sickness before checking activation availability. Added the control with sickness removed.
