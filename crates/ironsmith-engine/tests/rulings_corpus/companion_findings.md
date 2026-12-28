# Myth Unbound and commander ownership

The wave 9b fixture for rulings 44257–44259 ran all three interactions for each ruling. It reached a cost of five where four was expected after one command-zone cast. The command-zone example expects six after one cast, so this mismatch was outside the command zone.

The compiled Myth Unbound filter in `web/ui/public/cards/myth-unbound.json` specifies a commander cast by you, with no owner restriction. Ruling 44259 requires the discount to follow the owner's commander even when another player casts it. Check the compiler's cost-reduction filter for “your commander” and its evaluation in `decision/mana.rs`.

The revised fixtures separate the command-zone tax, owner's hand, and another player's cast from exile. The exile case grants explicit permission and checks both commanders are legal first. With one previous command-zone cast each, player B casting A's commander should pay four while B's own commander still costs five. Wave 9d isolated the failure to 44259. B paid a calculated five for A’s commander after one previous cast. The other two cases passed.
