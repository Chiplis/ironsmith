# Graveyard counting findings

## Undergrowth counts a token

Rulings 27986, 43183, 44785 and 53791 exercise the interval after a creature token changes zones and before state-based actions remove it. A's graveyard contains a real artifact creature card, an instant, a land and the transient token. B's creature card should also be excluded. Golgari Raiders and Rhizome Lurcher enter with two counters instead of one. Molderhulk gets two mana of cost reduction instead of one. Necrotic Wound reduces a 9-power creature to 7 instead of 8. Each result is consistent with counting the transient creature token as a card. These are isolated evaluations of that state. The tests do not demonstrate a player receiving priority with a token in the graveyard.

The original suite reused this setup for six other rulings. Those cases now omit the token so their own checks can run independently.

## Ravenous Gigamole

Ruling 52240 has Rest in Peace controlled by B. With a creature among the three milled cards, A gets zero cards in hand instead of one despite a chooser that accepts an eligible card. The corresponding normal milling scenario passed. The baked choice specifies Graveyard with no additional zones. This suggests the choice might exclude exiled cards even when the mill tracked them. The failed hand assertion precedes the exile count, so the exact point where the cards become unavailable remains unverified.

## Send to Sleep requires a rerun

In 57581, adding a second qualifying spell card before resolution still allowed the creature to untap. The initial fixture invoked an untap step while the turn was in first main and omitted the target assignment ranges. The revised test binds the target explicitly and advances to its controller's following turn. This is an open observation pending that control.
