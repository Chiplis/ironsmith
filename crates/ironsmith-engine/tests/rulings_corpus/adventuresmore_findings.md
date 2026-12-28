### Adventure and split-face observations (wave18a)

- 10728–31, 28136, 39810–11, 63155. Casting Curious Pair with actual cast actions produces two stack entries when the creature face should leave only the spell. Chancellor of Tales, Gorion, Lozhan and Storyteller Pixie should react to Treats to Share. Edgewall Innkeeper's inverse control works. The revised fixture runs the positive Adventure branch first and logs source IDs for the negative control.
- 23725. Finale of Promise with X=6 legally accepts the same instant/sorcery split card twice. Choosing Threat leaves two stack entries despite a single physical card, below the X=10 copy threshold. Check whether resolution reuses the previously moved card.
- 40214. Maestros Ascendancy supports the graveyard cast and consumes the sacrifice, but the resolved Treats to Share fails the Adventure exile check. The creature should remain castable. Check exile replacement precedence.
- 17310. Discover the Impossible leaves no spell on the stack after selecting Bonecrusher Giant. Stomp qualifies as a two-mana instant. Retest with explicit damage target and destination diagnostics to isolate picker behavior.

15008 and 74266 initially lacked the triggering event. They now enter via zone movement and use the engine's trigger queue.
