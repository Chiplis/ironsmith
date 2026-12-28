## Warp World, 74309–74318

The game shuffled the permanents away, but expected cards remained in libraries instead of entering. The fixtures use exact-size libraries, including extra cards for tokens. A separate case, 74318, replaced a creature's move to the library with exile. The creature was exiled correctly, yet the sole available land remained in the library. Check the compiler's count reference. In the published Warp World program the shuffle has effect ID 2 while the subsequent reveal reads the count of effect ID 0. These ten cases expose one early failure. Later steps such as Aura placement and trigger order remain unverified.

## Token creation versus entry, 11097, 17605, 18096, 31310, 51183, 63311

The baseline with A creating a token from B's effect passed. With B's Crafty Cutpurse in effect, B should create the token, so A's token modifiers should not apply. A's bonus-token cards still produced two tokens instead of one, and A's substitution cards left no original Witness. The compiled Cutpurse uses an entry-control replacement, the same action as Gather Specimens. This may be too late to change the creator and determine which modifiers apply. These six failures point to one shared distinction.

## Setup corrections

Enslave deals one damage to its token's owner, leaving 19 life. Temporary effects require a cleanup step before advancing the turn. The revised Gather Specimens, Conquering Manticore and exchange cases include it. Donate and Harmless Offering now bind both target slots explicitly. Recheck these on the next run.
