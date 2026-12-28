Wave 23h independent review

- 50315 Profane Procession remained on its front face after three activations targeting separate nontoken creatures. The two nontokens plus a token control (50318) stayed on the front as expected. This overlaps 50316 and blocks the later linkage assertion.
- 50381 Proft appeared in graveyard cast actions with only six other cards. The threshold requires seven once Proft moves to the stack. This observation concerns the menu only. The revised fixture also checks the seven-card control before reporting failure.
- 50390 Progenitor's Icon resolved normally with Elf chosen. With no type chosen the final ability raised IncompleteEvidence in effects/player/grant_next_spell_ability.rs instead of resolving without granting permission.
- 50146 Primeval Spawn produced only one stack entry for an eight-mana artifact and Fire // Ice. The selected half should cost two toward the ten-mana-value limit. The compiled aggregate filter precedes casting and may count both halves. A new two-plus-eight ordinary artifact control tests this hypothesis.

The remaining cases need reruns with corrected entry processing (50139), Treasure subtype checks (50468), stack payment receipt (50476), and explicit selection of a copy source (50506, 50508, 50509).
