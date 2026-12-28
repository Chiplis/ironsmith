## Wave22d independent review

- 9122 and 9123. Damage from the chosen Pyromancer is prevented when red as expected. After it becomes white, 2 damage is still prevented, leaving 20 instead of 18 life. Both the original permanent and the permanent spell that resolved behave this way. Added explicit current-color assertions. Check color revalidation when applying source-specific damage prevention.
- 9105. With only two Delver of Secrets cards in the library, Burning-Rune Demon moved a card to hand despite the different-names requirement. Front faces match. The distinct-name control now runs first.
- 8830. Chain Assassination was unavailable after producing Headquarters mana. The retest funds all printed pips except one generic, confirms one unit produced, and first verifies a fully funded cast. A failure isolated to Headquarters would indicate restricted mana eligibility or payment, without proving the reason.
