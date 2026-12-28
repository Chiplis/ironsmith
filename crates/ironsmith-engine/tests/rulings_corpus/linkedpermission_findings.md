# Exile permissions and player departure

Wave 16d produced 18 failures. The following two discrepancies have direct evidence in the original run.

- **Face-down exile visibility** (6895, 18512, 28088, 28095, 53647, 67790). A could inspect B’s card and B could not. After A left the three-player game, the card remained face down in exile but the rules API authorized at least one survivor to inspect it. The revised check reports B and C separately. In `game_state/object_state_and_events.rs`, `can_player_look_at_face_down_exiled_card` calls `controlling_player_for` on entitled viewers. In `game_state/turns_and_tracking.rs`, `direct_controlling_player_for` substitutes the next surviving player for a departed one to handle pending choices. That substitution wrongly transfers an inspection entitlement. This establishes a rules-layer visibility issue. Client disclosure was not tested.
- **Theater of Horrors** (67689). A could play the card after B lost life, then could no longer play it immediately after B left. `Condition::OpponentLostLifeThisTurn` in `condition_eval.rs` searches current opponents for life-loss history, which can omit B. The revised check compares C leaving with B leaving and verifies turn, priority and a hand spell.

## Retests needed

- 32329 compared an internal display label with the empty string. The engine treats both as nameless in `filter.rs`. A nameless-creature destruction effect now tests the face-up copy alongside the original and a named control.
- 15532, 15533 and 18364 previously moved objects directly to the graveyard. Revised tests destroy them through the effect executor. Token death is isolated from the nontoken replacement check.
- 47454, 47455, 47456 and 47459 failed during menu selection. Matching is now case insensitive with diagnostics and a check of the stored choice before evaluating triggers.
- 73441, 73443 and 73831 lacked the expected creature casting permission or transform trigger. The fixtures now activate the named source through the priority loop, including loyalty and tap costs, to distinguish announcement setup from permission or trigger failures.
