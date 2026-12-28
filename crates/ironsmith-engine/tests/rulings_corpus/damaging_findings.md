# Damage at zero life in wave 8b

Angel of Grace (2274) and Angel's Grace (2343) prevent all further life loss from damage when the player already has zero life. Five damage should reduce the player from 0 to −5. Controls starting at 8 and 3 life correctly ended at 3 and 1. In effects/life/life_change.rs, damage loss is capped by the nonnegative difference between life and the floor, even when life is already below that floor.

The excess damage fixtures gave planeswalkers counters but no base loyalty characteristic. Object::loyalty returned None and the damage code treated loyalty as zero. The revised fixtures verify loyalty before dealing damage. Necrogen Communion grants toxic 2, so its poison expectation now uses two counters. These changes need reruns.
