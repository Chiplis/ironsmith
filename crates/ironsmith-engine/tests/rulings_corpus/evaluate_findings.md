## 70232 — Tuya Bearclaw

Wave 8d produced 0/0 where the ruling requires 2/2. An actual attack put the trigger on the stack. The fixture checks no other creatures, a 6-power creature added in response, then a separate negative-power case. With only a −2/3 ally, X should be zero, leaving Tuya at 2/2. The observed 0/0 is consistent with applying −2 directly. Added separate checks for initial powers and a labeled assertion to identify the exact branch on rerun.

The compiled trigger uses `GreatestPower`. In `src/effects/helpers/value_eval/context.rs`, the maximum can be negative. Check how the spell's X is determined from that result.
