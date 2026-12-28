## Ratchet through Relentless Assault, wave 27e

- **52975, Relentless Assault.** During A's second main phase, B's spell untaps both attackers but schedules zero extra phases. The same setup with A controlling the spell passes (52973). In `effects/player/additional_phases.rs`, the `after_main_phase` guard requires the controller to be active. The unqualified “after this main phase” should grant the active player the extra combat and main phase.
- **52378, Read the Runes.** Drawing three and sacrificing the only permanent leaves three cards in hand instead of one. Declining to sacrifice discards all three correctly (52377). The catalog wraps the discard loop in one `UnlessPaysEffect`, so one sacrifice appears to pay for every draw.
- **52601, Reckless Crew.** With two Equipment and no Vehicles the decision maker sees an Equipment already attached during a subsequent choice. Both attachments should wait until choices are complete.
- **52660, Recommission.** The mana value two artifact returns as a creature under March of the Machines but has zero +1/+1 counters instead of one. Check how the entry condition evaluates continuous effects.
- **52244, Ravenous Gigantotherium.** With Glorious Anthem and one opposing target, the incoming creature has power four when its trigger is stacked. After changing its base power to ten, the opponent's creature took six damage. The expected allocation is four. The amount alone does not establish whether the failure is in allocation or the reciprocal damage.
- **52476, Reap the Past.** With X set to two on both the spell object and stack entry and exactly two cards in the graveyard, neither returns. This blocks checking public visibility. See also 52477–52479.
- **52923, 52925, Reins of the Vinesteed.** No trigger attributed to the Aura after the enchanted Goblin Rogue died and state-based actions ran. This blocks checking the new attachment. The revised test inspects the whole queue to rule out a change of source ID. See also 52926.

### Controls revised for rerun

The catalog path for Konda's Banner (52146, 52170) and the crime target (52152) were incorrect. Clone now explicitly chooses the Phoenix (52954). Rotbelly opponents each now have a genuine choice between two creatures (52252, 52253). Ravenous Slime uses a destruction effect (52257). Realmwalker checks the current static ability ID (52453). Reap uses the target order in the catalog (52470, 52471). Reflecting Mirror uses a fully cast Shock for the positive control (52798–52800). The initial run did not establish defects in those cases.
