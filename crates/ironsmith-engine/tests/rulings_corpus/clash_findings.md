# Clash family review

## Wick’s Patrol (75063, 75065)

Wave 9b recorded one queued trigger when the expected count was zero after milling fewer than three. The initial ability had no targets and the graveyard held exactly the available cards. Ruling 75063 requires no second trigger in this case. Both rows exercised the same failure. The compiled reflexive effect tests whether milling happened, with no apparent guard requiring three cards. The fixture now runs the full three-card targeting and response control first and reports the actual number milled if a short library fails.

## Whirlpool Whelm (74947)

The cast-time target extractor returned two requirements with one legal creature present. The spell has one target selected before clashing. The compiled win and fallback branches each contain a return effect referring to that creature. Check whether the extractor is counting both branches. This result concerns the extractor only. It does not establish how many prompts a player sees. Rows 74945 and 74946 previously stopped at this same assertion. They now independently test one legal target through a win with each choice, a tie and a loss.

## Fixtures awaiting rerun

Ordinary reveals are checked through CardRevealedEvent. The public reveal ledger caused failures for Augur of Bolas and clash spells. Yathan Roadwatcher (76327) now goes through casting so its intervening condition is satisfied. The earlier results do not establish engine bugs for those checks.
