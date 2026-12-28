Observed issues in wave25e, with controls for a follow-up run.

- 66539. Beacon of Kahless produced zero after an attacked opponent left. Retest uses three players so the departure cannot end the game.
- 66653. Chain Veil did not allow the expected loyalty activations on Jace entering later. The fixture now records the exact activation number and checks stack state.
- 66751. Dominion Bracelet granted +1 power but the ability was unavailable at twelve mana with power three. Eleven should be insufficient. Check cost determination before exiling the equipment.
- 66957. Dryad Arbor became a copy of The Flood of Mars but also had Island. The second condition should use current card types after the copy effect.
- 66962. Foretold Soldier was marked foretold after being controlled and exiled by another player but the owner was not offered a cast. The follow-up uses a real turn change.
- 66977 and 66979. The Fugitive Doctor granted a graveyard cast but three mana remained after paying the expected flashback cost. Verify whether printed costs or flashback grants are selected.
- 67038. Cruelclaw offered Goblin Grenade without a Goblin to sacrifice and then aborted resolution at cost payment. It should leave the card exiled and preserve the card in hand.
