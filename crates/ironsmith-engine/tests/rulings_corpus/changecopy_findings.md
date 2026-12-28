# Copy effects

- **24643, Followed Footsteps.** With its upkeep trigger pending, Upheaval returns both the Aura and attached Runeclaw Bear in the same instruction. The battlefield is empty before resolution. The trigger reports ObjectNotFound on the former Bear instead of producing one token from last known information. Compare 24642 and 24644, which keep an attached creature available.
- **72797–72800, Vesuvan Shapeshifter.** The entering creature retained its own name instead of Runeclaw Bear for a token, another copy, a normal creature and a modified creature. These failures occur before downstream checks of copiable values. The deployed definition uses an AsEntersEffectProgram with an optional object choice and a conditional CopyOfWithAbilities. The revised fixture records the actual candidate selected, to distinguish a skipped decision from failure to apply the copy.

The initial Hall of Mirrors probes looked for a triggered ability. The game stores Visit programs in spell_effect. Stage now selects the ordinary activated ability by legal action instead of assuming the last ability is always its copy ability.
