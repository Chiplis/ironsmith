### Wave 20f library selection failures

- **18819 / 18821 Dubious Challenge** — choosing no cards with a creature in the top ten aborts with missing selected-card evidence for the collection complement, before the library can be checked for its shuffle. An empty legal selection should leave all cards in the library.
- **14495 Culmination of Studies** — all three cards were exiled at X=3, but the following card remained in the library despite one blue card among those exiled. The explicit red, red, blue color checks all passed on rerun.
- **50713 Psychic Surgery** — after the opponent shuffled, an inserted top card preferred by the decision maker remained in the library. Inspect which cards are offered for exile and how choices are routed before classifying this as a timing failure.
- **23173 Fecund Greenshell** — Both a manual trigger and real battlefield entry left a top card in the library instead of hand. The real trigger reached the stack and resolved. A declined optional battlefield placement should cause the top card to enter the hand. The initial assertion did not record the card type, so the next run now checks land first with an explicit diagnostic and an accept control.

The five corrected cases passed on rerun. Their initial failures used synthetic trigger records, an incomplete flashback setup, or a mismatched creature type. In particular Radagast is an Avatar Wizard, so the no-match probe must use Wizard or Avatar.
