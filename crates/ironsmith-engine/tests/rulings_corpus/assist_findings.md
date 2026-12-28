# Tempt with Immortality needs a second acceptance check

Wave 6b rows 65897–65899 share one resolution fixture. The single-acceptance
control returned two creatures for the caster. Both opponents then accepted
in turn order but the caster still returned two creatures instead of three.
This is one observed discrepancy. It does not show that target selection
or opponent order failed.

The updated decision maker tracks distinct cards across prompts in case
simultaneous choices precede movement. The new assertion records selections
and all three graveyard deltas. If confirmed, inspect the per-opponent
conditional reward inside ForPlayersEffect in the compiled spell.
