# Siege copies can cast a spell without a transforming back face

Wave 4 failed all 35 `battles/copy_single` rulings, including r33616
(Invasion of Amonkhet), r33679 and r34216. These reproduce one rule failure.
A one-faced creature card or token that becomes a Siege copy should go to
exile when its last-defense trigger resolves. It cannot cast a spell. A
token then ceases to exist at the next state-based action check.

Each case starts with two defense counters. Removing the first causes no
trigger. Removing the last puts exactly the copied Siege's trigger on the
stack. Resolving it with an accepting decision maker leaves an unexpected
stack entry. The card and token probes run sequentially with the same
diagnostic, so the results cannot establish that both variants fail.
All 35 original Siege defeat controls, 35 transforming copies and 35
zero-defense copies passed. In particular, r33615 casts the underlying
card's own reverse face correctly.

The likely fault is in `src/effects/player/cast_source.rs` around lines
76–97. The intrinsic Siege trigger in `src/triggers/check.rs` requests an
other-face cast after exile. The cast effect checks for a transforming
layout only when the source name matches its trigger snapshot. The
copied Siege's name can differ from the card's name in exile. In that
case execution can reach the cast path without establishing that the
object has a valid reverse face. Check the physical card's eligibility
independently of name changes, while retaining support for resumed casts.
