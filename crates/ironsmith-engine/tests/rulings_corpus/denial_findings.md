# Spell and ability restrictions

## Intercessor’s Arrest (33419)

The enchanted creature retained both mana and nonmana activations. Only mana activations should remain. Bound in Gold (8111) correctly limited the same creature to mana activations. The catalog’s `ActivateNonManaAbilitiesOf` restriction uses the unresolved `__it__` reference for Intercessor’s Arrest, while Bound in Gold references `enchanted`. The attack and blocking restriction on both cards uses `enchanted`. This points to how the second sentence’s possessive pronoun is compiled.

## Desertion (16707)

The uncounterable creature spell stayed on the stack as expected, but entered under the Desertion player’s control after normal resolution. It should enter under its caster’s control. The counterable control entered under the Desertion player’s control as expected. The catalog registers a separate control replacement lasting until end of turn before it tries to counter the spell. That replacement appears to survive a failed counter attempt.

## Equinox (21100)

Equinox countered Wild Swing with one land and two creatures as targets. The destruction of the land must be certain. The Stone Rain control correctly left no spell on the stack. The Wild Swing artifact specifies a random choice of one from three, but `spec_acts_on_matching` in `src/resolution_forecast.rs` unwraps `WithCount` without considering the random choice.

## Fixture correction

Eight cases stopped at a missing becomes-tapped trigger. The helper directly set the tapped flag. It now resolves a tap effect and checks the source of the triggered ability and its life gain. Those original results do not establish a restriction bug.
