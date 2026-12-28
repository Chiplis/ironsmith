# Counting base power or toughness

In wave 10a, Sword of the Squeak (64727–28) left the equipped 4/4 at power 4 instead of 5. Zinnia, Valley’s Voice (76840, 76846) stayed at power 1 instead of 2. Both missed a base 1/1 with two +1/+1 counters. The count failed both for Boneyard Wurm with one creature in its controller’s graveyard and for a printed 4/4 set to 1/1. The fixtures checked the counted creature at 1/1 before counters and 3/3 afterward. They now also check the explicit calculated base characteristics after refreshing continuous state.

The catalog filters correctly specify a base comparison. Inspect `continuous.rs` in `filter_matches_with_characteristics_in_context` near lines 7063–7090. It subtracts counter deltas from the raw object's power or toughness. That cannot recover a value supplied by a characteristic-defining ability or a layer 7b setting effect. Compare the calculation against the recorded layer 7 base characteristics.
