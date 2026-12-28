# Restricted mana

In wave21b, 5381 Base Camp, 10143 Castle Garenbrig, 14169 Crucible of the Spirit Dragon, 15125 Dalakos, 19749 Eldrazi Temple, 44139 Myr Reservoir, 50074 Primal Beyond, 60297 Smokebraider, 60590 Soldevi Machinist and 65539 Tazri permitted a payment plan for an activation from hand. Each permitted the matching battlefield activation and rejected paying a resolving effect. These are isolated payment planner tests with mana abilities disabled after generating the restricted mana. They do not establish that a specific hand activation can be completed in a game.

In `game_state/mana_and_permissions.rs`, `activate_ability_source_filter_matches_payment_source` excludes the stack, then uses the supplied filter. The Base Camp and Castle Garenbrig artifacts have no zone restriction in that filter. Distinguish abilities of permanents from abilities of sources (including cards in other zones).

The Karn cast probe used a card in hand. The payment API checks the stack incarnation. Updated the probes accordingly. Narset offered three routes, which warrants checking each route for face-down casting, mandatory costs and actual mana paid before treating it as a gameplay failure.
