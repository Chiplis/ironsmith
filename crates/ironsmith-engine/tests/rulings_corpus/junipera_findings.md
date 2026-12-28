### Kaito, Dancing Shadow (35789)

Wave 22c offered a third loyalty activation after two separate combat damage triggers returned creatures to hand and the player activated the zero-cost loyalty ability twice. The single-trigger control (35790) passed. Kaito permits two activations that turn regardless of how many times this effect resolves. Check the additive extra-activation count in `src/effects/player/loyalty_activation_allowance.rs` and its use in `src/decision/legal_actions.rs`.

### Kamahl’s Druidic Vow (35835)

Wave 22e confirmed both selected legendary creatures entered, but one saw only one creature enter. Each has the same ability triggering whenever a creature enters. Because the spell puts them onto the battlefield simultaneously, each should see two entries. The different names avoid the legend rule.
