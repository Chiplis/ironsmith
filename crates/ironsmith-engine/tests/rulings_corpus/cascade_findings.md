# Time travel and casting a linked Adventure

Wave 6 shows two problems across 38 rows. The repeated rulings reuse the same interactions.

## Time travel

In 1661, All of History, All at Once starts with three eligible objects at two time counters each. The decision maker requests an addition, a removal, and no change. It observes three counters on an eligible object during a later choice. All objects should still have two until all choices have been collected. In effects/counters/for_each_counter_kind_put_or_remove.rs the engine executes each child operation inside the choice loop. This also blocks the Saga controls in 1660 before they can establish their final outcome. The nine lore rows do not demonstrate a separate problem with lore counters.

## Cascade and discover

Rulings 4601 and 8310 exercise a synthetic creature of mana value one linked to an Adventure costing one above the allowed maximum. Both tests observe the over-limit Adventure on the stack. The setup requests that face if the engine offers both. Only the creature should be available. The tests put a land and an over-limit card ahead of the qualifying card and check the number of cards in exile and the untouched library remainder.

These are representative tests for 11 cascade and nine discover rows. Both use the same offer machinery in effects/player/library_cast_program.rs. Inspect the mana value used to match the Adventure spell view in effects/player/runtime_helpers.rs. The exact cause remains unconfirmed.
