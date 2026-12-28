### Alexios, Deimos of Kosmos (1564)

After the upkeep trigger gives untapped Alexios to Bob, Alice remains his owner. Attacking Alice is correctly forbidden. Attacking Alice’s planeswalker failed, although the restriction applies only to Alice herself. The revised test checks an unrelated player first and reports both the planeswalker and the battle protected by Alice. In `static_abilities/combat.rs`, `CantAttackItsOwner::can_attack_specific_defender` compares the defending player with the owner, losing the distinction between attacking that player and a permanent.
