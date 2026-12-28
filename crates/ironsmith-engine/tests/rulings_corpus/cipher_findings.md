# Cycling triggers and landcycling choices

## Cycling another card

Eight wave 6 cases across Drannith Healer, Drannith Stinger, Flourishing Fox and Valiant Rescuer fail the same way (r18351, r18358, r24514, r72003). Each starts with the named permanent in play and a distinct artifact in hand with cycling {1}. After activation the artifact is in the graveyard and the cycling ability is on the stack, but the observer trigger is missing. Expected three entries including a preexisting spell. Observed two. Other cycling watchers passed.

All four watchers specify another card. The catalog encodes this as a matching-object filter with `other` set. In `effects/composition/emit_keyword_action.rs`, cycling stores the pre-discard object in lookback snapshots on the trigger event. In `triggers/other/keyword_action.rs`, the source filter checks the keyword payload's snapshot or a live object at the old ID. Neither path appears to read the hand lookback when the old ID disappears.

## Two landcycling abilities merged

For r32258, Igneous Pouncer should offer separate Swampcycling and Mountaincycling activations. The engine offered one. The catalog contains one activated ability with a combined Swamp/Mountain library filter. This moves the type decision from activation to resolution. Jhessian Zombies, Pale Recluse, Sanctum Plowbeast and Valley Rannet show the same failure.

Only the five announcement rulings require this check. The two other rulings per card test finding nonbasic lands and searching without drawing. Those fixtures now let the single action proceed against each qualifying land type separately.
