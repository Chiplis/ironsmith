# Into the Pit and face-down casting

Wave 6b row 33476. The top card is a six-mana creature with morph. Alice
has three mana, a sacrificial creature and Into the Pit. The face-down cast
was absent from legal actions. The negative control with no permission
passed. The updated fixture also checks the full-price top-card route and
the same three-mana morph cast from hand.

Into the Pit grants DerivedAlternativeCast::ZoneCastFromCardManaCost. The
implementation in grant.rs builds the price from the printed cost, while
decision/legal_actions.rs builds face-down actions from play-from grants.
Check that a face-down proposal can use this top-card permission and retains
the additional sacrifice cost.
