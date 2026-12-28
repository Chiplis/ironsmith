## Wave 16b damage checks

11 of 60 probes failed. These observations precede a rerun of tightened fixtures.

- 15719 Dead Reckoning put Lord of Extinction onto the library but dealt 4 instead of 5. Four cards remained in opposing graveyards. This suggests power was evaluated after movement. Added a pre-move power check.
- 24838 Form of the Dinosaur stacked the upkeep trigger on a legal opposing 2/20. Its controller stayed at 20 instead of 18 after resolution. Added a check for 15 damage to the creature before investigating the reciprocal damage. The invalid-target branch was not reached.
- 63192 and 63193 Strax stacked the reflexive trigger with the expected controller and target, but the selected 5/9 dealt zero instead of five damage. The creature's power equals Strax's toughness. Verify the tightened single-target control before attributing either failure to the engine.
- 73872 The Grand Evolution excluded the late entrant and animated artifact as expected. The earlier creature gained an ability but its staged activation dealt 0 instead of 3 to a 2/20. Revised the fixture to register linked faces and perform a real activation.

Pending fixture rerun, exclude 5296, 5304, 18186 and 25915 (target selection could exceed maximum), 70899 (transform event) and 40512 (entry history) from engine findings.
