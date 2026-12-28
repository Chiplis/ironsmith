# Alder F independent review, wave 27f

- **3884, Ashling, the Limitless.** Cytoshape changes Runeclaw Bear to Air Elemental before Ashnod's Altar sacrifices it. Ashling creates a token named Runeclaw Bear. The trigger correctly recognizes a sacrificed Elemental, but the token should copy the last copiable values, including the Air Elemental name and 4/4 body.
- **4102, Atemsis.** With both split definitions registered, Fire // Ice in hand fails to supply the sixth distinct mana value alongside 0, 1, 2, 3 and 6. Both halves together supply 4. The duplicate-four negative control passes. The ordinary six-value control in 4099 passes. Check the distinct mana value calculation on revealed split cards.
- **4270, Aura Barbs.** The two enchantment controllers each lose 2 life, but the creature enchanted with Holy Strength takes 0 instead of 2. The compiled text reverses the relation, looking for a creature attached to the Aura. Check the attachment filter in the second damage instruction. The revised test also checks source attribution independently using the actual spell ID.

**Fixtures requiring rerun.** 4076 and 4077 previously requested X=4 with two white and two colorless mana, then indexed an empty stack when payment did not complete. They now request X=2 and test excess X separately. In 4337 the exile correctly persists through the power change. The return control now advances priority to process pending duration-end returns after Auron leaves.

4008 is misattributed to a card with no corresponding X ability. 4199 requires infinite dice and counters. Both remain explicitly unsupported.
