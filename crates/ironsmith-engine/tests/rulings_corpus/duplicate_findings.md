# Calculated power and toughness bonuses

Both negative-power cases failed in wave 11a. The source had 2 power when the ability was stacked. A later modifier changed it to −4, which the fixture verified immediately before resolution. Both abilities granted trample, confirming the relevant effect resolved.

| Ruling | Observed | Expected |
| --- | --- | --- |
| 2820, Arahbo, Roar of the World | Attacking Cat became −8/−1 | Remain −4/3 |
| 18156, Dragon Throne of Tarkir | Other creature became −2/2 | Remain 2/6 |

Both applied −4/−4 instead of +0/+0. The Chameleon Colossus example under CR 107.1b directly addresses a calculated +X/+X bonus based on negative power. This case differs from setting or doubling a creature's power. The tests also specify −1 and +3 inputs, which the initial failures prevented from running.

Both compiled abilities contain a runtime ModifyPowerToughness instruction. In `src/effects/continuous/apply_continuous.rs`, that branch calls `resolve_value` directly for each amount. Compare `ResolvedPowerToughness::resolve_modifier` in `src/effects/continuous/resolved_power_toughness.rs`, which floors a calculated negative bonus while retaining explicit negative modifiers. Any fix must preserve intentional penalties and negative input values.
