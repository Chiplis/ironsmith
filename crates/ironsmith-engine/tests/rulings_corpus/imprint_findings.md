# Prototype Portal

In wave9a, 50581 exposed an ActivateAbility action for an untapped Prototype Portal with three colorless mana available and no imprinted card. X is undefined until an artifact is linked, so the activation should be unavailable regardless of available mana. The linked case 50580 passes. The runtime parser test in game_loop/tests/shard_13.rs checks the unlinked state before funding the pool. Compare the compiled card's dynamic cost and legal action filtering with mana available. The failure establishes an erroneous offer, without establishing that payment would succeed.
