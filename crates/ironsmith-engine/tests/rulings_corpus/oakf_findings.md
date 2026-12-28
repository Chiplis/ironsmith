# Oak F review

Wave 27e reproduced five failures after fixture corrections. Of 73 rulings, 67 passed and the retired planeswalker redirection ruling 56143 stayed excluded.

- **56107, Sarcophagus.** A creature death put an ability on the stack while the Ship already had the creature type. The noncreature control gained a charge counter, and becoming a creature before resolution correctly prevented the counter. The compiled ability has an intervening condition. Check acquisition-time evaluation of the effective source type for death events.
- **56491, Scalelord Reckoner.** With a Sol Ring as the only opposing nonland permanent, the trigger was stacked normally. Replacing the Ring with the opponent's Reckoner forced the two Dragons to target each other. The guard stopped the engine after 256 decision checks without a draw. Inspect mandatory-loop tracking in `game_loop/sba_triggers.rs`, especially a chain that continually adds targets without resolving any entries.
- **56568, Scavenger's Talent.** All Is Dust removed the level-two Class, but zero mill triggers reached the stack. Its own sacrifice should have produced one. The separate 56567 control triggered on sacrificing Evolving Wilds while the Class remained in play. Check last-known class abilities when handling sacrifices. The simultaneous Fervor variant was not reached.
- **56734, Scour the Desert.** The only creature card in either graveyard was Mortivore. The pre-exile toughness assertion confirmed one and the card reached exile. No Bird appeared. Inspect the tagged exiled object's snapshot used by `Value::ToughnessOf`.
- **56864, Screams from Within.** Doom Blade removed the enchanted creature. The Aura stayed in the graveyard even with its owner in control and another legal host available. The failure is in the ordinary return control. The stolen-Aura branch could not be verified. Inspect death trigger acquisition and resolution after the Aura changes zones.

The initial 56161 failure disappeared after the fixture preserved the Dragon restriction on the stack entry for Sarkhan's loyalty ability.
