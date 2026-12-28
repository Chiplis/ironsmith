# Entry and copy checks for mana costs containing X

In wave 11b Vesuvan Shapeshifter (72796) kept its own name instead of
copying the sole eligible creature, Witness 2, with the decision maker
accepting optional choices. The test could not reach the X assertion.
Its compiled entry program uses a MayEffect followed by a conditional
CopyOfWithAbilities. The revised fixture uses ordinary permanent spell
resolution to distinguish an entry-path limitation from a failure to copy.

Embodiment of Agonies (20294) previously entered with zero counters even
in the two identical {0} costs control. That direct move did not establish
whether {X} and {0} are distinguished. The revised test uses full spell
resolution with both identical and distinct cost pairs. Shifting Woodland
(58537) already had the copied name and expected mana value of two. Its
raw land object lacked a cost, so the revised printed-pip assertion uses
the calculated copy snapshot. These last two initial results do not
establish engine defects.
