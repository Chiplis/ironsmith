Independent review of wave20b

- 32579 Impetuous Protege went from 0/4 to −5/4. The only opposing creature is a tapped Runeclaw Bear under Disorient, with power −5. The greatest power is negative, so X should contribute zero. The attack modifier appears to use the signed result directly.
- 15895 Death’s Shadow tracked changes correctly at 9 and 11 life, then became 16/16 at −3 instead of 13/13. This repeats the negative-life bug in 15893, which explicitly specifies the floor. The revised setup includes Platinum Angel to prevent losing the game.

The other failures involved counting Angelic Aberration itself among the Angels or calling a library-to-hand helper that bypasses draw events. The revised fixtures exclude the source and resolve Concentrate.
