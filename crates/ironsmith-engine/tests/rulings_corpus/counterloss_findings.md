# Counter events, wave 12c

Four failures among 99 cases need a rerun with corrected event context. No engine discrepancy is confirmed yet.

* Consuming Fervor (13051) grants the upkeep trigger to its host. Filtering the queue by Aura source left an empty stack.
* Etched Slith (21496) and Rose Tyler (54897) required actual combat damage and attack trigger context, respectively. Manually staging the printed effects produced missing-event errors. Etched Slith now also selects the target during reflexive trigger announcement.
* Quicksilver Fountain (51304) placed no flood counter in the manually staged probe. The upkeep event supplies the active player who must choose a land. The revised probe checks the announced target before resolving and then tests removal of the source and the counter independently.
