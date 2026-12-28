# Wave 25f independent review

- **37395, Kopala**. A used Prodigal Sorcerer's tap ability targeting B's Kopala. The action succeeded with both generic mana still in the pool, though activating against this Merfolk should have cost both. The artifact includes ActivatedAbilityCostIncrease. Check how target costs are applied to activations with no printed mana cost.
- **37469 and 37471, Kotose**. Two same-named, one-mana creature cards were exiled from B's hand and graveyard as expected. With three mana available A lacked a cast action for at least one of the two. Neither test reached the later permission expiry or one-use checks. These are two observations of the same initial permission problem. A rerun distinguishes the two cards.
- **37795, Gideon, Battle-Forged**. After resolving the +2 targeting B's creature, transferring it to C, and advancing to C's next turn, an attack against player A was accepted. The creature should attack Gideon if able. The expiration may be tied to B's turn.
- **37798, Kytheon**. With two declared attackers plus one put in attacking, no transform trigger correctly fired. With three declared attackers including Kytheon and one leaving before end of combat, no trigger fired either. The second case should transform. Check whether departed attackers are counted.

Other failures need reruns. 37358 used a low-level executor that bypasses action legality. 37515 requested X=1 instead of 3. 37600 used a synthetic Aura without enchant restrictions.
