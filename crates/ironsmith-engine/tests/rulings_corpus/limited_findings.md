# Limited and Conspiracy draft

These checks exercise the engine’s `ConspiracyDraftState`. The separate Commander Draft API delegates picks and views to that same state but validates completed pools separately. The observed behavior is specific to these interfaces.

## Deck validation

- 60470, 60476, 60482, 60488, 60494, 60501 and 74405. After drafting a single copy, the validator accepted two copies of a snow basic or Wastes. External Forest and one drafted copy are legal controls. Both `game_state/conspiracy.rs::validate_deck` and `game_state/commander_draft.rs::validate_completed_pool_and_size` bypass the pool for every basic land. Only the former was run.
- 44657 and 57883. With ten Nazgûl or eight Seven Dwarves drafted, nine or seven should be allowed, respectively. The Conspiracy validator also accepted the final extra card. It checks quantities against the pool but omits individual card caps. Ordinary four-of exceptions passed.

## Draft actions and visibility

- 3106–08. The Archdemon was face up in its opponent-visible pile but `current_pack_view` revealed every card name to its holder. The function checks only viewer equality. This failure precedes the later random-pick checks. The fixtures now use a single remaining card to force the next pick's identity.
- 842. Aether Searcher on the last pick required a note immediately, before the next pack was opened. The generic public-note field cannot infer a future pick. `record_conspiracy_draft_choices` transfers colors and passing players, not next-card names. The separate game-state name setter takes an externally supplied result.
- 9563. The original fixture attempted two simultaneous picks and was rejected. The revised fixture uses ordinary picks and checks where the two remaining cards go. The pass loop always passes to the adjacent player without consulting Canal Dredger. Confirm the revised fixture before attributing its result.

## Unsupported selection types

1111, 12198 and 38484 are capability gaps. `DraftSelection` has a single optional exchange ID. The public API cannot express taking the entire pack with Agent of Acquisitions, exchanging two Librarians or turning Operatives face down. Requests for the extra cards fail ordinary count validation. The one-Librarian exchange and its ordering controls passed. The parsed `DraftAction` values in `ironsmith-core/src/static_ability_model.rs` describe additional instructions, but the pick loop does not consume those values. The rejection does not establish a separate ordering bug.
