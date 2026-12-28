### Powerstone tokens produce double mana

Rulings 2858–2860 and 3417–3419 reproduce one issue across all three shared Powerstone tests. A single activation of an untapped Powerstone produces two colorless mana instead of one (manaeffects.rs line 180). The source taps and the stack height remains unchanged. Both a fresh predefined token and a copy of a tapped token reproduce it. The Eldrazi Scion control produces one mana through the same activation helper. The amount assertion fails before spending restrictions are checked.

In src/cards/tokens/powerstone_token.rs the ability specifies one colorless in both mana_output and Effect::add_mana. The activation path in src/special_actions.rs applies mana_output and then executes additional effects. Check the token definition first. These are repeated observations of the same token, not separate bugs in every card creating it.
