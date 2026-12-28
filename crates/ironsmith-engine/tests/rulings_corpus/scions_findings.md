# Renowned Weaponsmith permits an off-battlefield activation payment

Wave 6b row 53183. After resolving the mana ability, the payment query
correctly allows an artifact spell and the ability of an artifact on the
battlefield, and rejects an ordinary effect payment. It incorrectly allows
the same generic payment for an artifact source in the graveyard. The
revised test uses the generic pip of Scrapheap Scrounger's ability, which
can actually be activated in the graveyard.

The materialized ability_source_filter specifies Artifact with no zone.
GameState::activate_ability_source_filter_matches_payment_source excludes
the stack, then applies this filter. Check the compiler's treatment of
“abilities of artifacts” as a reference to permanents.
