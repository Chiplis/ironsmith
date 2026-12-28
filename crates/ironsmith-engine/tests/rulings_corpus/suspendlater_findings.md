## State carried by delayed spells

* Ertai’s Meddling correctly returned the same physical card to the stack after upkeep, but Willbender cast face down came back as a face-up 1/2 instead of a face-up blank 2/2 (21261), Think Twice cast with flashback did not finish in exile (21266), and Reach Through Mists with Desperate Ritual spliced drew a card but generated zero red mana instead of three (21268). The tests verify the initial face-down and splice states and the physical identity after the delay. Check what spell details survive the delayed stack reconstruction.
* Rod of Absorption (54596) exiled Alpha after it resolved as expected. Beta was countered after Rod’s trigger resolved and did not reach the graveyard. Check that the exile replacement requires resolution.
* Recheck Draugr Necromancer (18365) with a destruction effect instead of a raw zone change, and Fevered Suspicion (23462, 23466) with only opponents’ cards counted in exile.
