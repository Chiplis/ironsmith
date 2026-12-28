# Maple A, preliminary review of wave 22d

- 45819, Notorious Throng. The three-player test deals 2 damage to B, 3 to C, and 4 to the caster. The engine produces two Faeries instead of five. The caster’s own damage received must be excluded, but C’s damage must count even if C leaves. The original log does not identify which of the two boards failed.
- 45926 and 45929, Numa. The reflexive trigger accepted two Elf targets but did not offer the decision to divide three counters on announcement. This blocks the second check of how a subsequently illegal target affects those counters.
- 46003–46006, Nyota Uhura. Resolving the permanent leaves its chosen number absent, including requests for 0 and 4. The scenarios stop before checking the cast triggers, so this is one candidate entry issue.
- 46154, Ob Nixilis. A single one-power attacker is the control. The multi-attacker combat simulation passed through combat damage and produced a trigger even though total life loss exceeded one. Check aggregation of simultaneous life loss in combat.

The identity and Kami dispatch arms were absent in the tested executable but present in source at review. The equipment, Sages, noncombat life payment, and Ring loop fixtures were revised for retest. Observed Stasis retained the correct tap state, so the independent card draw assertion was removed from its tap-state ruling.
