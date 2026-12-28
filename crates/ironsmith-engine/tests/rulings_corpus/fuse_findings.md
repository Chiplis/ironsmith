# Toil // Trouble rejects a legal fused announcement

Wave 6 rows 68901 and 68908 both failed during target assignment. The active
player has both halves in hand, pays the full fused mana cost, and chooses
the same opponent for each half. The opponent has an empty hand, two cards
in their library and 20 life. The engine cancelled the cast with “targets do
not satisfy the stored targeting requirements” before either half resolved.

The expected result is two cards in hand and 16 life. Toil draws two and
loses two life, then Trouble counts that hand for two damage. Both printed
halves independently say target player. Choosing the same player is legal.
The Give // Take control accepts the same creature for both halves.

Inspect the target requirements extracted for the fused program. The Toil
artifact has a player declaration plus a draw and an aliased life loss.
Trouble has its own player declaration and a reference to that player's hand.
The immediate rejection comes from assigned_target_ranges in
game_loop/priority_apply.rs. The precise lowering or assignment defect still
needs confirmation. These two rulings expose one observed failure mode.
