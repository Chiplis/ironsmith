## Declaration and targeting checks

* **35012 Jasmine Boreal of the Seven** rejects an ability-free 3/3 Human blocking an ability-free 3/3 Goblin. The card should restrict only blockers with abilities. Its compiled BlockSpecificAttacker checks no_abilities on the attacker but the blocker predicate merely requires a creature on the battlefield. The failing initial legal block precludes testing the later vigilance grant.
* **16350, 16352, 16353, 16355 Delif's Cone and Cube** fail the prerequisite for the timing comparison. After an ordinary paid activation the stack lacks the expected ability with a single target. Both compiled activated abilities have empty choices and use ChooseObjectsEffect before ScheduleDelayedTriggerEffect. Choosing the attacker during resolution misses targeting at activation. These four cases describe one suspected compilation issue, not four independent timing bugs.

The initial single-defender harness left the final declaration flag unset. Use the complete declaration rerun for all other observations, especially windows for unblocked creatures.
