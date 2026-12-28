# Airbend accepts X = 1 for the fixed price of {2}

Wave 6b confirmed ten illegal casts in r22, r33, r41, r1259, r1265, r1270, r2686, r2691, r27196 and r74953. The ruling for Aang, Airbending Master (r22) requires X = 0 when casting this way.

Each named airbend effect exiled a creature with printed cost {6}{X}. The nonowner could not cast it. Its owner could cast it with two mana and could not with one. The fixture supplied a third colorless mana before proposing the cast and submitted X = 1 only when the engine offered a positive X choice.

The cast completed with one mana left and the same creature on the stack. The assertion at `detain.rs:347` observed X = 1 on that stack entry. Resolution was never reached. See `/tmp/corpus-wave6b.log` lines 5, 11, 16, 54, 59, 64, 79, 84, 587 and 1767.

Check whether the airbend casting method reaches the forced-zero branch in `src/game_loop/priority_cast.rs`. The helper `selected_fixed_from_zone_price_without_x` there specifically matches a FromZone method with a fixed cost.
