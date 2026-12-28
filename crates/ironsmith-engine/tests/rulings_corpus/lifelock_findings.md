## Teferi, Timeless Voyager — provisional early phase-in (65684)

A controls Teferi. B temporarily takes A's creature. The printed −8 targets B and phases out that creature. The archived run passed the control-transfer and immediate phase-out checks, then failed at the first B untap after cleanup. The creature was already back. Teferi's restriction lasts through the end of A's next turn, so the creature should return under A's control at B's following untap. Other temporary-control tests without that extra restriction passed.

The catalog contains a separate phase-in prohibition with duration `YourNextTurnEnd` on objects tagged `phased_out_0`. Check the tag capture in `src/effects/restrictions.rs` and expiration through cleanup in `src/game_state/turns_and_tracking.rs`. The revised test sets the cleanup step explicitly and checks the prohibition immediately after resolution. Rerun to separate a missing restriction from early expiration.

The nine linked-exile results from this batch were fixture failures. The original chooser deferred pending returns. Both branches now use an answering chooser and establish the link through the actual exile-until effect.
