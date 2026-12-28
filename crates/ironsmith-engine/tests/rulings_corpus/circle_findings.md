# Damage prevention and return damage

The first wave 9 run showed two independent discrepancies in the printed programs.

- **Acolyte’s Reward** (416–420, 422, 425). With three white mana symbols among permanents on resolution, the protected creature took the first two damage in 416. In 422 and 425, the first point hit the protected creature and the other creature took none. The shield should have prevented the two and dealt two to the second target. In 418, making only the second target illegal also lost the shield. For 419–420 the engine rejected creature followed by player as a pair of targets during announcement, despite the second instruction allowing any target. Check how the compiler orders and links the two target requirements. The devotion permanent leaves after resolution to check that X has already been fixed.
- **Vengeful Archon** (72539–40, 72542–43, 72546–48). At X = 3 a five-damage hit cost the protected player two life as expected, but the targeted opponent lost zero instead of three. The unpreventable control in 72539 and the illegal-target control in 72543 succeeded before the legal cases failed. Inspect the return-damage instruction for a player or planeswalker target. Divine Deflection passed the analogous timing probe. Wave 9c reproduced all seven with the activated-cost X flag set explicitly. In the catalog definition the prevention effect is followed by a separate conditional on the prior effect's prevented amount. That conditional appears to run during ability resolution, before damage is actually prevented. This is a likely explanation, pending runtime tracing.

## Exclusions pending rerun

The four Flaring Pain and Unstable Footing exceptions (24246–47, 71580, 71585) occurred in a shared spell-resolution helper that also resolves Harm’s Way and Safe Passage. The fixture now supplies explicit target assignments for Harm’s Way and identifies the failing spell. Do not attribute these exceptions to the named cards without isolating the failing instruction. The synthetic planeswalkers in 54309–10 and 71453 lacked printed loyalty, and 69168 assumed a Clue token’s name equaled its subtype. Both fixtures have been corrected.

## Wave 9c fixture review

The three Quest for Pure Flame panics (51232, 51238, 51240) were in diagnostic code that read a sacrificed source by its former object ID. The diagnostic now handles a departed source. Acolyte’s Reward now identifies the any-target slot by player eligibility and binds the intended recipient there, even when both chosen targets are creatures. Recheck these cases before counting an engine issue.
