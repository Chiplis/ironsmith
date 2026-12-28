# Last known characteristics, wave 14c

- 43585 Morbid Bloom, 43622 Morgue Burst, 54327 Ritual of the Returned. Mortivore and a second creature card are in separate graveyards. Mortivore counts itself, so the pre-move value is 2. Observed one token, one damage, and a 1/1 token respectively. All three results match reevaluating the characteristic after removing Mortivore from the graveyard.
- 44164 Myrkul. The printed Witness 1 copied a legendary Witness 6 in play and received two counters. The enchantment token loses the counters but takes the copied name Witness 6. It should copy Witness 1 as it existed in the graveyard.

The first run also had ten incomplete trigger contexts, three missing entry snapshots, stale IDs after Aether Vial changed zones, and an erroneous assumption that Oversimplify skips the player who exiled nothing. Fixtures now enqueue the relevant events or resolve the entering creature as a spell, follow stable identity and check the zero-power token. Jett Reno and Sandbender Scavengers await rerun with tap and reflexive trigger context.

Wave 15e independent review

- 43585, 43622 and 54327 still return 1 instead of 2. Added an assertion to separate incorrect Mortivore power in the graveyard from use of a stale or post-move value. 44164 still names the token Witness 6 instead of Witness 1.
- 35253 and 44818 received the tap event but missed the draw at power 5 and milled zero rather than two cards at power 2. The fixtures now also mark the creature tapped and verify trigger source, target and pre-exile power. Retest these controls before attributing both to snapshot handling.
- 44155 produced zero tokens instead of two with the Construct exiled in response. The independent sacrifices fixture also fails before testing exile. Count this ruling once.
- 47581 gave the caster's token power 5 even though both exiled creatures belonged to the opponent. Check whether the power sum is shared between players. This failed prior to the power-boost variant.
- 55965 ended with an empty stack. New diagnostics distinguish a missing initial death trigger from a reflexive ability dropped when checking mana value against the departed creature's power.
