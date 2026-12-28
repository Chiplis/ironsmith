## Maple C review, wave 24f

- **46859 One with the Multiverse.** The zero-mana action list lacks the prototype option for Frogmyr Enforcer from hand. Check the free permission in combination with a prototype alternative in cast action generation.
- **46968–46969 Opportunistic Dragon.** A captured Human correctly loses flying and cannot attack, yet a creature-death trigger appears when the Dragon dies. The pre-death state should still suppress that ability. Inspect the snapshot used when gathering leaves-the-battlefield triggers.
- **47011 Oracle of Bones.** The cast prompt failed to include both opposing permanents as legal targets for Wear // Tear. The fixture now delegates the targets to the engine's default chooser and verifies both targets on the resulting spell. Cross-check the missing fused permission in otherface_findings.md.
- **47206 Orim’s Thunder.** The kicked spell destroys a red one-mana artifact but leaves zero damage on a creature with protection from blue. The white spell should deal one. Added a mana value control. Check last known information for the destroyed first target.

Rerun the other failures after fixture changes. Oona uses the ordinary options menu for color. Opal Palace requires commander actions. Oracle en-Vec's attack legality probe used the live game and recorded an attack. Assassin target labels can be just the planeswalker's name. Osseous Sticktwister now has two hand cards per opponent to require a discard decision.
