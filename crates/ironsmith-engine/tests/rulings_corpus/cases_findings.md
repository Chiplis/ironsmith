# Previous-turn spell counts and creature cards

The wave 6 failures involve two separate rules.

## Werewolves and Call of the Full Moon

Breakneck Rider’s reverse face (r8432) and Call of the Full Moon (r9381) both produced an upkeep trigger after each player cast one spell. Neither should trigger. Both require one player to cast at least two spells. The zero-spell and single-spell histories behaved as expected. The revised fixture also exercises two spells by either player before the split case.

The compiled definitions for both have the same intervening condition, `TurnHistory::SpellsCastLastTurnAtLeast(2)`. In `src/condition_eval.rs`, that predicate reads `game.turn_store.spells_cast_last_turn_total`. The current predicate cannot distinguish two casts by one player from one by each. Other rulings checked by these tests also encountered this failure. Sage of Ancient Lore originally failed earlier because it had zero toughness in the empty-hand fixture.

## Case of the Gorgon's Kiss

In wave 6b, r10016 reproduced a solve trigger after just two creature cards and one creature token went to the graveyard this turn. The ruling requires three creature cards and explicitly excludes tokens. Five lifecycle tests for the same card (r10008, r10009, r10011, r10012 and r10013) stopped at this shared check before reaching their own assertions. These six failures establish one bug. They leave the later lifecycle behavior unverified.

The fixture moved two creature cards from hand to the graveyard by effect. A clone at that point correctly produced no solve trigger at the end step. The original game then moved a creature token from the battlefield to the graveyard, applied state-based actions and drained pending events. The end-step check at `cases.rs:293` found a trigger from the Case before resolution.

The compiled condition counts `MovedZones` records with a Creature filter. The card noun appears under presentation metadata and the filter lacks a token exclusion. The history check at `src/turn_history.rs:3057–3080` matches a retained snapshot, so removing the token later leaves that history intact. Any fix should preserve token events for conditions that count creatures dying.
