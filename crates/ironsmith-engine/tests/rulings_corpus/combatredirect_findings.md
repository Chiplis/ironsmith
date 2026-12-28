## Portal Manipulator, 49710–49714

The three-player fixture declares A's Master of Diversion attacking B, with C controlling Propaganda. The attacks and defending-player triggers are checked and the unmodified control taps B's blocker. B then resolves Portal Manipulator during the declare attackers step. Its trigger reaches the stack with only C as a target. The chooser selects A's attacker whenever offered a creature slot. A is an opponent of C and the target is still attacking. Propaganda is not a restriction on selecting targets.

This reproduces a targeting discrepancy in all five tests. Inspect the dependent creature filter and stack target assignment. The downstream checks for switching defenders, attack trigger counts and costs are blocked by the same discrepancy. The negative check outside the declare attackers step passes before the failure in 49714.
