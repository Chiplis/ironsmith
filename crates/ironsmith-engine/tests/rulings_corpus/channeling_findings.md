# Wave 12d mana and activation review

- 11035 Charmed Pendant has a red-red card ready in its library but offers no runtime mana ability. The timing restriction does not remove mana status. Check the explicit library-movement exclusion in `ActivatedAbilityRuntimeExt::is_runtime_mana_ability`.
- 40630 and 40632 Mana Web triggers, yet resolving it leaves Island untapped after a white/blue land produces white. The possible blue output must count too. The passing response case already tapped Island to pay its own cost.
- 56221 and 56222 Sasaya successfully activates without tapping but the opponent cannot see the six cards in hand while the ability is pending. `physical_card_viewable_by` checks active reveals and public hands. This failure precedes the seven-land flip check.
- 69651–69653, 69655, 69657 Treasure Nabber correctly transfers the tapped artifact. Control persists through the intended recipient's next cleanup instead of expiring during it. In the three-player case it stays with B when C should regain it. `continuous.rs` checks YourNextTurnEnd by inclusive turn number while cleanup_end_of_turn removes only ordinary end-of-turn effects. This establishes a cleanup boundary problem, not persistence into a subsequent turn. Tap, mana and initial transfer assertions passed.

37762 Kydele used a low-level zone-moving draw helper without draw event history. The revised setup resolves a draw effect and asserts its history before activation. Await rerun.
