# Rakdos Headliner accepts an unpaid echo cost

Ruling r51707 requires sacrificing the permanent if its controller cannot discard a card. Wave 6 passed the decline and accept cases with a card in hand, but the Headliner remained on the battlefield when the player accepted with an empty hand. Ruling r51708 shares this check. Its trigger test on gaining control already passed.

The compiled echo payment is a fixed one-card discard. In `src/effects/composition/cumulative_upkeep.rs`, the engine simulates the payment and rejects impossible or failed outcomes. In `src/effects/cards/discard.rs`, a discard of one with no cards can return an empty outcome because the guard requiring full payment depends on `targets_are_cost_choices`. Check how this flag propagates during echo. The fixture now also checks the hand size when the cost is payable.
