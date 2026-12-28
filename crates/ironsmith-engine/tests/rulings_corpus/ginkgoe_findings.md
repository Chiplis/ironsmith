### Giant Shark (26650 and 26651)

* The undamaged blocker triggered the Shark. Damage dealt after blocks is too late. Both compiled trigger branches carry the “was dealt damage this turn” predicate. The revised test explicitly checks marked damage before blocks. Rule 26652 supplies a passing pre-damaged control.
* The pre-damaged creature blocking the Shark’s bandmate failed to trigger the Shark. Retest uses the engine’s band declaration function and checks that the Shark is marked blocked before counting triggers. Inspect the event generation for indirect blocks.

### Glen Elendra's Answer (27194)

A spell and an opposing ability were removed and the controller’s spell was retained. Only one Faerie appeared instead of two. Retest now uses an actual Prodigal Sorcerer activation and an opposing Opt to rule out missing metadata in the earlier synthetic ability.
