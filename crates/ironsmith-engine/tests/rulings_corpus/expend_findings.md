### Mana receipts and conditional effects

Wave 7a isolated these discrepancies at resolution. The tests provide the mana receipt on a spell already on the stack, so they do not establish how a normal cast records payment.

- Dawnglow Infusion (15584) gives the right life total but two gain triggers instead of one with both colors. Four related rulings check distinct properties and now test only the relevant life total or copy behavior.
- Jeleva (35110) exiled 16 cards in total instead of eight after a four-mana cast and an exile-and-return. The second entry was uncast and should exile zero. Check the zone-change reset in game_state/zones_and_characteristics.rs, which clears snow and X payment data but appears to retain the ordinary mana receipt.
- Once and Future (46779) returned two cards to hand instead of one with two green mana. Both graveyard targets were legal. The second should go on top of the library unless three green mana were paid.
- Savage Punch (56353) recorded zero fight damage instead of three with two 3/8 fighters and the 4-power creature removed before resolution. The fight should still happen without the bonus. The separate replacement reminder (56355) now uses an explicitly labeled representative with an actual “instead” clause.

Byway Barterer tested drawing from an empty library and Unexplained Vision inferred scry from pending events. Both were inconclusive. Their revised controls supply cards and observe the scry decision after drawing, respectively.

## Wave 8b review

All four listed discrepancies reproduced. For Dawnglow Infusion, each single-color control yielded a single trigger before the two-color failure. Jeleva's original paid entry exiled the expected four from each library before the additional uncast entry. The revised Once and Future and Savage Punch probes bind the targets explicitly and check legality to rule out an ambiguity in the synthetic stack entries. Recheck those two before drawing conclusions about the cause.
