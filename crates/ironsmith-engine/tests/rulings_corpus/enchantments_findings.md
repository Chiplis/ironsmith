# Attachment failures in wave 20c

- Three Dog (68144, 68147–48). With two other attackers, one with shroud and one protected from enchantments, two Holy Strength permanents remained instead of just the copy on the shrouded creature. The updated probe checks sacrifice and both destinations before checking copy state. The first failure blocks the later properties. Inspect prospective Aura attachment legality during token creation.
- Valduk (71958). With one Aura and one Equipment attached before death, the trigger produced one Elemental after death. The live comparison produced two. Replaced the staged ability with a real beginning-of-combat trigger and verified the initial attachment count to isolate last known information.
- Simic Guildmage (59335). The Aura remained on the original creature instead of moving to its controller's other eligible creature with shroud. Only the Aura is targeted. The new probe records the target and requires a legal destination at resolution.
- Cass (10111) and Reins (52926). After death and state-based actions, the legal return left the Aura in the graveyard. Recheck with explicit trigger and graveyard controls to separate event matching, attachment tracking, and return.
- Flickerform (24419). The bestowed card stayed in exile. Added checks for the delayed trigger and ordinary returns before checking the bestow exception.

Excluded two setup issues pending rerun. Heavenly Blademaster (30336–37) lacked the actual enters event in a manually staged ability. Light-Paws (38820) requires a real Aura cast. Both now use the full corresponding action.
