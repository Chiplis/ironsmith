## Juniper B review

Wave 23f identified these candidate engine failures. Each needs confirmation after fixture changes.

- **36121 Kasmina, Enigma Sage**. A colorless planeswalker granted Kasmina's loyalty abilities removes one of the three cards from the library with the last ability. None of the blue, red, or colorless cards shares a color with that source. Check the source used by the shared-color search filter and whether the colorless case is treated as a wildcard.
- **36227 Kaya the Inexorable**. The visible face-down legendary card remains uncast despite its owner having permission to look at it. The hidden case correctly produces no spell. Check the emblem's exile filter against the card's face-up characteristics.
- **36255 Kaya, Intangible Slayer**. The exiled permanent was an Aura via continuous effects but created one token. Its printed card is a creature enchantment. The last ability should test whether it was an Aura before the move.
- **36257 Kaya, Orzhov Usurper**. Preventing damage leaves both players at 20 even though the targeted opponent owns three exiled cards and the controller should reach 23. Check whether the gain references the damage outcome instead of the exile count.
- **36259 Kaya, Spirits' Justice**. Removing the exiled creature card before resolution still turns the 1/1 Spirit into a 2/2. The in-exile control (36260) does produce the expected 2/2. Verify the choice excludes objects that have left exile.

The other four failures had fixture issues. The revised cases 36075 and 36290 supply actual triggering events, 36186 uses a face-up transition and queues combat damage, and 36261 now checks that all three chosen creatures leave and the unchosen fourth remains.
