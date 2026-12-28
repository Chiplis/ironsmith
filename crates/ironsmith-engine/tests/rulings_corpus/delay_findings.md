## 61700 and 61701 — Spiny Starfish

A shield created but never consumed made no tokens, as expected. Actual destruction consumed a shield, tapped the surviving Starfish and cleared its damage, yet no end-step trigger went on the stack. Both the Starfish's own shield and a shield created by another permanent gave this result. One regeneration should produce one trigger and one Starfish token.

The compiled trigger checks `SourceRegeneratedThisTurnCount >= 1`. In `src/effects/permanents/regenerate.rs`, the one-shot replacement body taps, clears damage and removes from combat. It does not advance the turn count. The counter increment in `src/game_state/object_state_and_events.rs::use_regeneration_shield` operates on a separate shield store. Added a check immediately after successful regeneration to isolate the missing count.
