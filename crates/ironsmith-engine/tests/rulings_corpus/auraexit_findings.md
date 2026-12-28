## Aura and Equipment findings from wave 15e

- **14300 Cryoshatter.** Reattaching the Aura after the tap trigger went onto the stack destroyed its new host. The original tapped permanent must remain the one destroyed. Check the captured event object against the current enchanted object during resolution.
- **23047 Fealty to the Realm.** The monarch correctly moved from departing player B to A, but the creature owned by C had no current controller after departure. Both its owner and the Aura's owner were still playing. Compare the passing Aura-owner departure case 23048. Check departure processing order against the monarch transfer.
- **25387 Fumble.** The Aura moved to the sole other creature despite protection from artifacts making the Equipment ineligible. Both attachments should remain unattached if there is no common legal host. The ordinary and hexproof controls passed.
- **70405 Twisted Fealty.** A Wicked Role appeared even with only the mandatory target supplied. With two different targets in 21191–92 it appeared on the first creature instead of the second. Check target assignment for the optional attachment instruction. Eriette now uses Asinine Antics so her checks are independent.

The 1305–06 fixture originally picked Ajani's Chosen itself when looking for a Cat. It now excludes the source. These fixture changes await a rerun.
