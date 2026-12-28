- 65269 Tamiyo, Seasoned Scholar. Both orders start with six in hand and draw five. When Necrodominance is earlier and the emblem is later, cleanup still requests a discard. The reverse order expects six discards and serves as the control. Check timestamp ordering of maximum-hand-size effects.
- 30704 Herigast. Empty hand with the optional exile accepted drew zero, expected three. Changed the setup to cast the last card so the trigger carries the actual spell event. Confirm on rerun.
- 63044 and 67949–50 were missing actual triggering events. Replaced synthetic entries with a real monstrosity activation and permanent resolution, respectively.

## Independent wave 20e rerun

Four failures remain in 71 checks. No further fixture change indicated.

- 30704 Herigast now really cast as the final hand card. Stack depth two and zero cards in hand passed. The accepting decision maker saw the trigger resolve with zero draws instead of three. Check whether exiling an empty hand incorrectly counts as failure to pay the optional cost.
- 67949 and 67950 share a single failure. With the creature present, the mandatory three counters and three discards both passed, including the clause specific to 67950. After exiling the creature before its entry trigger resolved, the controller discarded three cards instead of zero. Check whether the condition tests success when no counters can be placed. This is one issue, not two.
- 65269 reproduced. With the emblem first and Necrodominance second, cleanup correctly went from 11 cards to five. With the order reversed the engine still requested a discard after the five-card draw. This isolates timestamp ordering.
- 63044 passed on rerun.
