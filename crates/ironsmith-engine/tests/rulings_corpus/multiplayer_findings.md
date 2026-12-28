# Two-Headed Giant checks

- 49900 Predatory Advantage generated one trigger on the opponents’ shared end step with neither having cast a creature. It needs one per opponent. The home end step correctly generated zero.
- 16216 Defense Grid taxed A's one-mana instant to four on teammate B's turn. A and B share the active turn. Check the cost modifier's active player comparison.
- 3372 Arena Trickster, 18542, 42726, 62774 and 74560 generated zero queued triggers on the first instant of the opposing team's turn after correctly generating zero at home. The revised fixture also checks already-stacked triggers and refreshes effects after setting the active team. Confirm on rerun before classifying.
