## Wave 27e independent review

The original run failed 12 of 57 checks. The revised fixtures require a rerun.

- **19564 Egon** exiled the only graveyard card after Egon left before resolution. The one-card case should exile nothing and draw a card. Companion ruling 19569 explicitly covers this. The two-card control still requires exiling both.
- **19448 Echoing Assault** saw the attacking Clone copy Grizzly Bears, but found no token after the attack trigger resolved. The revised check asserts the actual stack target and clears stale choices. Expected a 1/1 Bears token.
- **19755 Eldritch Evolution** did not offer the intended search range after sacrificing a transformed Delver. The revision checks the front-face mana value of one before sacrifice. The separate zero-value and copied token case 19751 passed.
- **19852–54 Elemental Expressionist** left only the pending Opt spells on the stack. Each instance granted should trigger once on exile. The revision checks the exile destination, collects state-based triggers into the same queue and clears stale targeting choices.
- **20021 Ellywick** granted trample and haste but the 2/2 stayed at two power after completing one dungeon. The zero-dungeon control passed. The retest checks the dungeon count and refreshes continuous effects before reading power.
- **20069 Elspeth Conquers Death** offered Divination for three mana after a two-mana increase and one-mana reduction. The retest attempts the offered cast and requires four mana for success.

### Fixture corrections

- **19870 Elementalist's Palette** now activates its restricted mana ability and taps the artifact so its other unrestricted mana ability cannot pay the control cost.
- **19913 Elfhame Sanctuary** now executes both draw steps. The prior predicate only checked static battlefield abilities.
- **20030 Eloise** now explicitly chooses the original in the legend rule decision. The general state-based action helper skips legend decisions.
- **20121 Eluge** now taps both Islands before testing the mana threshold. Their flood counters still count, but they cannot produce extra mana.
