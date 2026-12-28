# Win and loss checkpoints

- **22158 Exquisite Archangel and 38652 Lich's Mirror.** Combat damages the controller and a creature lethally in one step. The engine did not offer the controller a choice of the conflicting destinations during state-based actions. The revised fixture checks both pending death and loss before asking for the choice. Compare the synthetic replacement in `rules/state_based.rs` with each printed card's replacement program.
- **38661 Lich's Mirror.** In a Two-Headed Giant game the team lost in at least one of three paths despite the Mirror controller having nine cards available. The controller should draw seven and set team life to twenty, leaving the teammate's permanents alone. The revised diagnostic distinguishes shared life, teammate decking and explicit loss.
- **59319 Simic Ascendancy.** A real upkeep trigger at twenty growth counters failed to win after the source left. It should use its last counter count. The paired nineteen-counter test correctly did not win. ID 59320 now isolates removing a counter with the source remaining.

The Vision Skeins fixtures now check the winner without requiring the losing player's spell to remain trackable. Blazing Sunsteel now exercises simultaneous combat damage using an equipped blocker.
