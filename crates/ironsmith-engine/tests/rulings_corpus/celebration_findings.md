# Tribute and simultaneous token entry

## Tribute

Eleven cards, including Fanatic of Xenagos (r22700) and Flame-Wreathed Phoenix (r24111), offered the opponent the choice and correctly placed the counters when accepted. The counter event credited the entering permanent's controller instead of the opponent. The declined branch produced the unpaid trigger without counters.

In `src/events/processing/mod.rs`, `apply_tribute_response` reduces acceptance to a paid label and a counter count. It passes no opponent identity to `apply_trait_enter_with_counters`. Counter placement triggers in `src/triggers/counters/counter_put_on.rs` use the recorded source controller to identify the placing player. The revised test installs both controller and opponent observers before the choice.

## Stampede Surfer

In a four-player game, r62297 produced three triggers for individual creature token entries and three for “one or more” entries. The latter should trigger once. The compiled attack trigger executes a `ForPlayersEffect` and appears to give each opponent's token its own entry event. The individual-entry control confirms all three tokens entered.
