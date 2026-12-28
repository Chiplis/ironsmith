## 29990 — Harvest Wurm

The `consume` and `costchoice` tests independently put the actual entry trigger on the stack while Harvest Wurm was on the battlefield. With no basic land card in the graveyard and a chooser willing to accept any offered alternative, the Wurm stayed on the battlefield in both. It must be sacrificed. In `consume`, both controls had already passed. Returning an available basic land saved the Wurm, and declining that return sacrificed it.

The compiled `UnlessActionEffect` alternative requires returning exactly one basic land from the graveyard. In `src/effects/composition/unless_action.rs`, the feasibility check allows unrecognized alternatives. `src/effects/zones/return_from_graveyard_to_hand.rs` uses the default cost capability. The apparent gap is offering a return with no matching card and treating acceptance as payment. Count this once across both families.
