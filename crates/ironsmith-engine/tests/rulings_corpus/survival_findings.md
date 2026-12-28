# Second main phase and postcombat triggers

## Survival and a departed source

In early7, Cautious Survivor (r10297) gave no life instead of 2, and
Rootwise Survivor (r54874) did not animate the land. Both scenarios tested
an untapped and a tapped source remaining on the battlefield first. Those
controls passed. Removing the tapped source before resolution caused the
failure. The same pattern appeared on r15022, r16239, r27208, r31650,
r37373, r54132 and r56402. In `src/condition_eval.rs`, `SourceIsTapped`
queries the live tapped set even after the source leaves. Compare
`SourceIsSaddled`, which checks the exact departure snapshot. A creature
that untaps before leaving should use its untapped state.

Early7 ran the departure branch for timing and duration rulings as well.
The updated cases isolate that branch to rulings about source departure.
Rip's reveal count now uses the opponent's public view callback. Its
power-at-departure check (r54129) depends on the tapped check succeeding.
The previous failures on the story designation used an SBA helper that
explicitly skips the legend rule, so they are not evidence of a defect.

## Life lost by a departed opponent

In a three-player game B lost 2 life and then lost the game. Neheb, the
Eternal (r44836) produced zero mana instead of 2. Florian, Voldaren Scion
(r24480) left all four cards in the library instead of exiling one after
looking at two. Controls with B still in the game passed. Both use the
postcombat life-loss total. Check `Value::LifeLostThisTurn` in
`src/effects/helpers/value_eval.rs`, which resolves a set of player IDs
before summing history. Current opponents can omit a player who already
left.
