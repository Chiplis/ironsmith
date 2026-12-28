### Joraga Treespeaker (35447)

Wave 8c found a runtime mana ability on an Elf but did not find the corresponding activation in legal actions. The fixture uses a level-five Treespeaker and a second Elf, both under the active player's control. Each is cleared of summoning sickness before use. Both should tap for two green mana apiece without adding a stack entry.

The failing assertion precedes payment, so the run does not establish an incorrect mana amount. Check whether the legal-action generator uses the same indices as the effective abilities after the level grant. The original diagnostic does not distinguish the two Elves.
