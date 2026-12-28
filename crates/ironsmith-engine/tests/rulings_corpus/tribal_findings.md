# Graveyard tokens can incorrectly enable delirium

All 23 observed wave 2 checks of the shared token ruling failed, including Angel of Deliverance (2259), Autumnal Gloom (4430), and Deathcap Cultivator (15920). These are repeated observations of one counting error.

A graveyard with an instant and a sorcery reported two card types and no delirium. A real artifact creature card correctly increased the count to four and enabled delirium. A token with the identical characteristics also produced four and enabled delirium. The token should leave the result at two and false because it is not a card.

The fixture models the interval before state-based actions remove a token and queries both the card type count and the delirium condition. It does not exercise each card's complete resolution or establish how often gameplay reaches this interval. Spell copies were not tested.

In `src/condition_eval.rs`, `count_distinct_card_types_in_graveyard` iterates every graveyard object without excluding tokens. The separate `Value::CardTypesInGraveyard` path in `src/effects/helpers/value_eval.rs` filters by zone and owner and produces the same incorrect count.
