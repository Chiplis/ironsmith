# Life effects triage

Wave 11a observations below refer to the initial run. Two fixture changes require a central rerun.

## Damage and loss replacements

- **57796 and 64454**. At 3 life, the protective effects correctly left the player at 1 after 5 damage, allowed full lifelink, and did not protect against direct life loss. With Platinum Angel keeping the player in the game at 0 life, 4 damage incorrectly left them at 0. They should be at −4. In `src/effects/life/life_change.rs`, the damage cap uses the nonnegative difference between life and the floor, even if life is already below that floor.
- **2276 and 57797**. With the shared team total at 3, 5 damage directly to the protected player correctly left 1. Damage to the teammate instead left −2. Both should leave the team at 1. Check the player-specific lookup in `GameState::damage_life_floor` in `src/game_state.rs`. Team life is shared even though damage is attributed individually.
- **63523**. After A resolved Stunning Reversal, an effect making teammate B lose the game eliminated A. The team should survive with 1 life, only A drawing seven cards. The solo scenarios passed. Investigate how `prepare_player_loss_scoped` in `src/events/processing/mod.rs` evaluates team replacements before a player's loss is expanded to a team loss.

## Trigger qualification

- **23993**. Renewed Faith's cycling trigger resolved from a card in the graveyard and granted 2 life. Firesong and Sunspeaker incorrectly queued a damage trigger. The normal 6-life spell should qualify. In `src/triggers/life_damage/you_gain_life.rs`, the source check strips the stack zone and spell-kind restrictions before comparing characteristics. This allows an ability from a white instant card to count as a white spell.
- **39838 and 64753**. Ludevic missed the draw after the player who lost life left the game. Sygg missed the trigger after an opponent lost 4 and conceded. Both should retain the relevant loss history. Confirm Sygg after the recipient correction below.
- **64758**. Sygg triggered after two opponents each lost 2. Neither reached 3. The compiled condition compares `LifeLostThisTurn(Opponent)` with 3. The evaluator in `src/effects/helpers/value_eval.rs` totals loss across the selected players. This condition needs to test each opponent separately, firing at most once. The fixture includes two opponents losing 4 each as a positive control.

## Fixture corrections

The initial 64754–64757 failures checked the active player's hand on another player's turn. Sygg offers its controller a draw. Ludevic offers the active player a draw. The fixture now stocks both libraries and checks both hands. For 20759 the initial decision maker left Clone as Clone. The fixture now explicitly chooses Enduring Angel before testing whether the single-faced copy can transform. Neither initial observation establishes an engine defect.
