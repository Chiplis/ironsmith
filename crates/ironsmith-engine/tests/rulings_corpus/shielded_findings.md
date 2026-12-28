### Duration and scope of granted effects

* Glaring Spotlight (27094) correctly leaves a later creature targetable, but the blocker check allows blocking it. The no-blocking rule lasts for the turn and includes later entrants. Inspect how the restriction's affected set is determined.
* Cliffside Rescuer (11807–11808) fails a controller-sensitive targeting assertion. The protected object should retain protection against B even after B gains control. A should still be able to target it. Recheck after adding sacrifice of the source and detailed controller diagnostics. These tests include damage and graveyard sources and should be counted as one candidate issue.
