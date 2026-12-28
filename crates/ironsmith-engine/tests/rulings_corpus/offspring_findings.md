# Wave 5a entry triggers

## Fabricate prompts before resolution

Accomplished Automaton (358) and Ambitious Aetherborn (1928) require choosing counters or Servos during resolution. Across 46 rows, the fixture recorded one two-option decision by the time it had stacked the sole entry trigger. It expected zero before resolution. This makes a player's choice available to opponents while they can still respond.

The compiler builds fabricate as a two-mode choice with the endure flag in `ironsmith-core/src/keyword_tokens.rs`. The engine's `effects/composition/choose_mode.rs` exposes that choice as a modal specification. In `game_loop/sba_triggers.rs`, `choose_trigger_modes` announces it when putting the trigger on the stack. The separate resolution handler already checks whether the creature is gone. The timing assertion fired before testing that fallback, so these results do not establish a separate failure to create Servos (357, 1927).

## Squad copies generate three entry triggers for a one-or-more observer

Endless Foot Assault (20715) and Galadhrim Brigade (25628) require simultaneous entry. With three payments the printed squad trigger resolved once and created three correctly named copies under the expected controller. No token cast was observed. An independent enchantment watching one or more tokens enter triggered three times instead of once across 18 rows. The unpaid control created no copies.

Inspect the per-token entry loop in `effects/tokens/create_token_copy.rs::commit_token_copy_original` and the destination object list used to recognize a batch in `game_loop/targeting.rs::suppress_duplicate_one_or_more_zone_change_triggers`. Different singleton destination lists cannot coalesce there. The observed behavior does not by itself distinguish separate entries from an observer grouping bug. Securitron Squadron (57301) stopped at this assertion before counting its own triggers.
