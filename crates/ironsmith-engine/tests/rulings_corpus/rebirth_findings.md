# Regeneration and destruction, wave 11a

- **16667, Descent of the Dragons.** The shielded creature remained on the battlefield but the effect produced a Dragon. A creature that regenerates was not destroyed. Inspect the generated ForEachTagged conditional, which checks last known object characteristics.
- **66028, Terastodon, and 70055, Tuktuk Scrapper.** An Elephant appeared and one life was lost respectively in cases requiring no graveyard reward. The tests compare normal destruction, regeneration and replacement with exile. New diagnostics distinguish the latter two because the original run did not log the mode. Inspect the predicates for actual graveyard entry.
- **61699 and 61702, Spiny Starfish.** After a shield preserved the creature against destruction, no end-step trigger appeared. Without regeneration zero was correct. The compiled intervening condition references SourceRegeneratedThisTurnCount. A new control checks that history before checking the stack.
- **2176, Ancient Adamantoise.** One marked damage disappeared during cleanup before regeneration could be tested. The static ability applies a persistent damage flag through restrictions. The fixture now refreshes continuous state before cleanup.

Recheck 28840 with a real Grimgrin attack establishing the defending player, and 27974 with post-payment state-based actions allowed to move the lethal Grave-Troll to the graveyard before inspecting its old counters. Neither initial result independently establishes an engine defect.
