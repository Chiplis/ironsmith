# End-step behavior

- **32617 Impromptu Raid**. The revealed creature lacked haste immediately after resolution in wave20b. The catalog's activated program moves the card using a reveal tag, then assigns both haste and the delayed sacrifice to `Source` instead of referencing the moved card. The test now confirms battlefield arrival and refreshes continuous characteristics before testing for haste. The stolen-creature branch checks the separate sacrifice and duration rules.
- **10244 Cauldron Dance**. Two delayed triggers with an empty hand correspond to distinct return and sacrifice instructions. The original test expected one. The updated test resolves both and checks the returned creature's destination.
- **11008, 27893 and 24008/24010** require a rerun. Attacks now use actual declarations so attack history and the crew tag are available. Phoenix uses destruction with continuous effects refreshed to exercise the death replacement.
