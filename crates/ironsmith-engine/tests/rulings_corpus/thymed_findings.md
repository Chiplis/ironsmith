# Wave 25f independent review

* **74888–74890 Whims of the Fates.** All three setups return the internal error from the simultaneous preparation fallback in effects/executor_trait.rs. The spell cannot complete the pile action. These cases share one execution failure, so the fairness and attachment assertions were never reached.
* **75783–75784 Wolf of Devil's Breach.** In the no-mana branch, the 1R payment cannot be made. The hand lost its only card after the attack trigger resolved. The catalog puts PayManaEffect and DiscardEffect inside a MayEffect sequence. Check that payment failure prevents discarding. The updated fixture verifies zero available mana and one card before resolution.
* **75653 Witch-king, Sky Scourge.** The original 3-power Wraith became 5/5 in response. Three cards were exiled rather than five. The printed program sums tagged triggering objects. Verify which snapshot supplies power. The rerun explicitly asserts the new power and labels the leave-play branch.
* **73795 Volrath's Shapeshifter.** With a synthetic creature card lacking printed stats on top of the graveyard, the name changes and the creature becomes 0/0 rather than retaining its own 0/1. This is a synthetic edge case. Check whether the representation can distinguish undefined stats from a printed zero before attributing it to a normal card.
* **74307 Warp Speed.** Tranquil Thicket was tapped under both first and last replacement order policies. The revised fixture checks neither entry is suspended or waiting for a replacement program. Confirm the actual order prompt before assigning a cause.

The rerun uses the attached restriction action for Volrath’s Curse, an explicit alternative target for Vronos, a tapped snow land for Winter’s Chill, the mana action payment path for Wizard’s Rockets, a real counter effect for Wizard’s Staff, and an explicit second main phase for World at War.

## Wave 27h independent review

- **74070 Wall of Shadows**. Word of Blasting incorrectly listed Wall of Shadows as a legal target before the modal case was reached. The retest refreshes continuous effects and gathers both results. The ordinary Wall should be legal for both spells. Wall of Shadows should be legal only for the spell that could target a non-Wall in another mode. The check in `targeting/computation.rs` consults the individual requirement filter, so the modal exception warrants separate verification after the control passes.

On the 74070 rerun, the Word of Blasting control correctly rejected the
Wall. The modal spell also rejected it, even though another mode could target
a non-Wall. This isolates the difference to the modal case in this fixture.
