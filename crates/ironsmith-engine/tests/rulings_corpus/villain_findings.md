# Multiplayer and Archetype findings

## Archetype suppression after departure

Rulings 3123, 3127, 3131, 3135 and 3139 reproduce a grant that becomes active after the Archetype leaves. Two opponents control creatures with the printed keyword. Both lose it, and both correctly regain it upon departure. A third creature with no printed keyword receives a spell-like end-of-turn grant while the Archetype is present. Its keyword is absent at first but appears after departure. The ruling says the grant to this creature should never have been created. The engine may be suppressing an already-recorded grant only during characteristic calculation. The creation path has not been isolated.

## Villainous choices

With three players, B chooses first. The harness snapshots B's hand and life as C is asked to choose. The Dalek Emperor control changes the battlefield before C chooses.

- Sycorax Commander, 64737 and 64738. B starts with three cards and six in the library, chooses discard and redraw, and has zero cards when C is prompted. Two should be in hand. The compiled draw reads the iterated player's count minus one. Check whether the discard returns a per-player count to that expression.
- Missy, 42845 and 42852. A controls one artifact creature. B chooses damage, yet B still has 20 life at C's prompt. B should have 19. This observation does not distinguish missing damage from damage applied too late.

The first failed assertion stops each scenario. These runs do not establish the results of choosing the second option.
