### Modal back faces and transformed permanents

In wave 12b, Mutagen Connoisseur (44033) gained 1 power and Oculus Whelp (46381) produced a death trigger before Delver had transformed. The only other double-faced candidates were a modal land and a meld result. Neither should count. The catalog entry for Bala Ged Recovery // Bala Ged Sanctuary labels both faces `TransformLike`. The check in `GameState::is_transformed_permanent` accepts that layout. The fixture now reports classifications for all three objects. This is evidence for a modal-face classification error, not proof of a meld error.

### Turning a face-down permanent face up

Panoptic Projektor (47895) produced one Pyrotechnic Performer trigger instead of two. This assertion stops the run before Pine Walker's count is checked. Sumala Sentry (63708) produced zero triggers instead of one, so neither missing-permanent resolution branch ran. Both fixtures confirmed the object changed from face down to face up.

Both catalog definitions constrain the turned permanent with `face_down: true`. Check the compiler's event filters against the post-event snapshot used by `PermanentTurnedFaceUpTrigger::matches`. A pre-event characteristic may be tested after the permanent has turned face up.

Cult of the Waxing Moon (14502) had an incorrect positive control. Insectile Aberration is Human. The revised control and entry case both use Stonewing Antagonizer.
