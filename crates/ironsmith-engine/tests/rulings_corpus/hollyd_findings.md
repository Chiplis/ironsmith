# Wave 24g independent review

* **29480, Gyruda, Doom of Depths.** Runeclaw Bear was the sole even-valued creature among four cards milled under Leyline of the Void. The engine did not return the Bears to the battlefield. The catalog's ChooseObjectsEffect limits selection to Graveyard, even for cards recorded by the mill effect that went to exile instead. The updated test runs a no-Leyline control first and reports the final zone.
* **29776, Hand of Vecna.** With one card in hand, a 2/2 equipped creature and a separate 2/2 named Vecna both became 3/3. Only the chosen creature should get the bonus. The catalog applies a power and toughness change to a filter matching either category without a one-object selection.
* **29753, Hammerhead Tyrant.** The target menu rejected Hill Giant after a Walking Ballista announcement requesting X = 2. The updated diagnostic reports the actual stack X and legal targets. Verify that X was paid before treating this as a triggered mana value defect.

Other initial failures used the wrong activated ability index on lands with mana abilities, failed to register the meld result, or created a fetch-counter card directly in exile. The revised Haldan scenario actually attacks with Pako before placing Haldan on the battlefield.
