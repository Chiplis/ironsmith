# Revealing another land in the same batch

In wave 6, ten reveal lands including Choked Estuary (r11284) entered tapped when a matching land entered alongside them from hand. The fixture uses one move-all instruction and accepts the first eligible card. The ruling permits revealing the other land before it leaves the hand. This is separate from the missing Breeding Pool route in the shock-land fixture.

The reveal replacement in `src/events/processing/application.rs` uses `hand_replacement_choice_candidates`, which reads the current hand. Check when the batch removes the other land relative to candidate selection. The revised fixture compares simultaneous entry and single entry for the same pair of cards and the same decisions. It also checks forced tapped entry and an unrelated card in hand.
