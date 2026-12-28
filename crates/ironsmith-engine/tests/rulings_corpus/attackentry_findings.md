Kaalia of the Vast (35699) declared an attack on B. After her attack
destination changed to C before resolution, the Dragon entered attacking
C, although the trigger should remember B. The fixture now checks the
original declaration explicitly before changing just the combat record.

Echoing Assault (19445) triggers and accepts an attacking nontoken
creature as a target. It then resolves without producing a creature.
The original attacker remains present and attacking the same player.
The missing token prevents checking the subsequent attack trigger count.
