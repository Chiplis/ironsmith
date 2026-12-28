## Death and exile

* Malicious Eclipse 40560 and 40561 put an expected exiled creature into the graveyard in wave18c. Initial toughness checks for both controllers and the caster's creature going to the graveyard passed. The new assertion distinguishes sacrifice, control change, and late entry so the next run can locate the gap.
* Phylactery Lich 48844 and 48845 found zero counters on a shrouded artifact. The previous fixture called a direct zone move. Reused the simultaneous-entry fixture's stack effect to run the full entry replacement before judging this failure.
