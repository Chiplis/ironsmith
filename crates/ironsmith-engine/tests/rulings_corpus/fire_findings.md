- 22987 Fathom Fleet Swordjack dealt 1 after Reconnaissance removed it from combat, despite an empty attackers list. It correctly dealt 1 when it left the battlefield. Check fallback to the remembered defender while the source is still in play.
- 23086 Fear of Sleep Paralysis. Tapped Pili-Pala with a stun counter still offers its untap mana ability under the opponent’s removal prohibition. Control without Fear also offers it. This tests cost eligibility in the action list.
- 23165 Feather exiled B’s Giant Growth after A cast it on A’s creature. It should go to B’s graveyard. Check ownership in the resolution replacement.
- 23352 Feral Encounter had no stack entry at next combat after looking at five lands. Added a combat phase marker and separate queue assertion to distinguish trigger creation from target selection.
- 23446 Festering Wound produced two upkeep triggers, but both resolution orders left the controller at 20. One order should add an infection counter first and deal 1.
- 23564–65 Fiery Bombardment sacrificed a Shivan Dragon or Crackleburr. Both costs have two red symbols, yet B lost zero life. Added a target assertion to separate targeting from counting symbols of the sacrificed creature.
- Fixture corrections for 23536 test opponent and controller separately. Fight with Fire 23634 and 23636 now measure Jace’s actual loyalty decrease, since he entered with three counters before four extra were added.

The full rerun of 23352 confirmed exactly one delayed trigger in the queue.
After the engine processed that queue with both legal creatures available,
the stack was empty. The index error is from inspecting the missing entry
in the test. The engine did not panic. Verify target assignment before
drawing conclusions about the subsequent damage.
