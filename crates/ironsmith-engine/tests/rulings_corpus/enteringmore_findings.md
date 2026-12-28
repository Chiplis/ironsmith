Independent review of wave21b

* Bounty of the Luxa 8130. With three flood counters, the intact enchantment gives three mana and no card. After removal with the trigger on the stack, it drew as expected but also produced three mana. The counter-removal branches should be mutually exclusive. Case 8131 now checks only the multiple-counter branch and explicit removal.
* Dreampod Druid 18524. The enchanted source creates one Saproling while present. After leaving with the trigger on the stack it creates zero. The intervening condition should use last known enchanted status.
* Guardian Project 29186. In the absence of duplicates, one card is drawn. Moving the entering Grizzly Bears to its owner's graveyard in response still drew one, although the matching graveyard card prevents this. The three cases previously stopped on this same check. Separate controls now exercise blink and duplicate-name modes independently.

The Hornbeetle fixture now places counters using a resolving effect identifying the player, since direct counter insertion does not publish the event needed by turn history.
