# Wave 25 verification

- 47372 Ouphe Vandals. A shrouded Jayemdae Tome legally activates and the Vandals target its stack ability. Resolution fails to both counter and destroy. Split the combined assertion to distinguish which operation failed on rerun.
- 47654 Own the Day. The same-turn second main phase offers no cast for {3}{R}{R} after attacking one opposing player who subsequently lost in a three-player game. The planeswalker control in 47653 passed. Check whether battlefront counts only surviving opponents.
- 47684 Pack Leader. The attack trigger resolved, then Pack Leader left. A Dog blocked by a 2-power creature took two combat damage instead of zero. Check the lifetime of damage prevention created by a resolved trigger.
- 47704 and 47705 Pact of the Serpent emitted two target requirements where one player is expected. Rerun via actual casting to distinguish helper output from illegal target prompts. The creature type should be chosen only at resolution.

Retest 47428 with the spell identity recorded before the zone change, 47737 with an actual Aura entry trigger and 47953 with a native linked acquisition. The earlier manually staged triggers lacked context.
