# Wave 19b Sigil of Valor

Sigil of Valor 59070 equipped a 2/2 creature that attacked alone. Its controller added a single other creature while the trigger was pending. The resulting attacker was 4/4 where the trigger should give +1/+1 for the one other creature. This is consistent with counting the equipped creature too. The subsequent check after removing the other creature did not run.

Room entry, Arcane Lighthouse and Rhystic Shield had fixture issues. The revised tests use a zone move for a locked Room, select the nonmana activation, and explicitly decline payment while Sol Ring is available.
