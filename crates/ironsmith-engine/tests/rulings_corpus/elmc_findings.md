## Wave24e triage

- 17835 and 17836. Don & Raph's attack triggers resolved with one artifact controlled. Divination was not offered at the reduced cost. The retest explicitly starts the postcombat main phase, sets priority and verifies the full-cost control before testing affordability. Investigate the next-spell affinity grant before attributing either failure to stacking or tax ordering.
- 18036 and 18037. Down for Repairs failed to bind the opponent plus the opponent's Attraction using the direct target builder. The retest uses ordinary casting, checks the Attraction subtype and asks for both targets through the casting prompt. These failures do not yet establish a resolution or junkyard issue.
- 17892. The fixture reversed attacker and blocker in both calls to can_block. Corrected the calls to test the Sculpture as blocker.
