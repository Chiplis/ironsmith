# Combat rulings in wave 6

* Battlefront (37441, 37749, 54250, 75936) counts one of two opponents when the second leaves before the attack trigger resolves. Korok gives +1/+1 instead of +2/+2. Draw, exile and token counts also fall to one. Planeswalker controls passed. In turn_history.rs, TurnHistoryCount::OpponentsAttacked checks historical defenders against the current opponents list.
* Siren's Call (59464) appears as a legal cast at the beginning of the opponent's second combat. The first combat and intervening main phase checks passed. The ruling permits it only before the first declare attackers step.
