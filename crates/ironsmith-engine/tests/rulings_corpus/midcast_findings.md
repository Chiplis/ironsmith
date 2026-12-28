Chancellor of the Spires (10740) and Galvanoth (25772) both let a willing
player reach the sacrifice prompt for a free spell with no valid payment.
The resolver errors out in priority_cast.rs (No valid permanents available
for spell sacrifice cost) instead of declining the impossible cast. The
fixture now tests the payable control first.

Aryel (3735) lacks the second activation with black mana, no summoning
sickness on Aryel, a second untapped Knight and a 1-power opposing
creature. Check target legality before the X choice. A zero-power control
distinguishes prefiltering at X=0 from a general activation failure.

The global tax was also taxing the opponent's test response (25077 and
56236). Sins of the Past (59408) uses a granted alternative distinct from
the printed overload. Both fixture assumptions were corrected for rerun.
