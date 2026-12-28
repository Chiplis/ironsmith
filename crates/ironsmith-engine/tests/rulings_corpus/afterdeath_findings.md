# Death trigger ruling conflicts

## Homicide Investigator (31332)

The April 12, 2024 Wizards ruling in the frozen snapshot describes a trigger for each nontoken creature that dies with Homicide Investigator. The current catalog text in `web/ui/public/cards/homicide-investigator.json` groups one or more deaths into a single trigger and limits the ability to once per turn.

The control kills only the Investigator and expects one trigger. The second case kills it alongside two other nontoken creatures under the same controller in a single state-based action. The test preserves the historical expectation of three triggers. A result of one in that case agrees with current Oracle and should be classified as a ruling conflict, not an engine defect.

## Athreos, Shroud-Veiled and Syr Vondam, Sunstar Exemplar

* **Exile qualifications disappear.** In wave 10c, 4129 and 4137 reported one trigger where zero were expected in unmarked controls. The compiled Athreos trigger requires a coin counter and a battlefield origin on the graveyard branch. The exile branch checks only creature type. Syr Vondam similarly drops the controller qualifier on the exile branch, which is a risk identified in the definition. These branches are visible in the generated cards' `payload.definition.abilities` and in their canonical text.
* **Missing simultaneous departure triggers.** In 4121 and 4123, the queue was empty where one trigger was expected for a marked creature departing with Athreos or for marked Athreos itself. The latter setup supplies five more black mana symbols and verifies Athreos is a creature. In 64941 the queue contained zero of the two expected triggers for Syr Vondam departing with two other creatures. Each test covers both graveyard moves and exile. The failing assertions did not print the iteration, so the failing destination still needs isolation. Inspect zone-change trigger lookback for combined “dies or is put into exile” abilities when their source also leaves. Controls with Athreos remaining in play and marked creatures (4126, 4134) passed.

31332 was added after wave 10c. The historical discrepancy above is independent of these five recorded failures.
