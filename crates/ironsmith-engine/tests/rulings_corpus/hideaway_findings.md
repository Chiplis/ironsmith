# Asmodeus lets its controller view the face-down card

In wave 6 r3911 and r3912, Asmodeus the Archfiend replaced a draw by exiling the top card face down. Exactly one card entered exile and the opponent correctly lacked permission to see it. The controller query `can_player_look_at_face_down_exiled_card` returned true. This effect grants neither player a look. The assertion stopped the test before the source left play, so r3911's later incarnation behavior is unverified.

Inspect `DrawReplacementExileTopFaceDown` in `static_abilities/misc/replacements_and_rules.rs`. A top-only ChooseObjectsEffect identifies the card before the exile instruction. Check whether that selection falsely records a viewer. In `effects/zones/exile.rs`, the exile path carries earlier viewers into face-down exile.
