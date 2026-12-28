## 34630 — Ivy, Gleeful Spellthief

With shroud on Ivy and a legal original target, resolving Ivy's trigger left two spells on the stack. Only the original should remain. The compiled ability first copies the spell and then applies `RetargetStackObjectEffect` with `AllToFixed(Source)`. The retargeter skips illegal slots, leaving a copy behind when the new target cannot be used. Added a check that Ivy is excluded from legal targets while the original creature remains eligible.

## Fixture changes awaiting verification

The simulated casts omitted the saved stack entry needed when copying an already countered spell (34635). They now retain it, as the ordinary cast path does. The two-target probes used identical target specifications on consecutive effects, which the engine interpreted as one reference. A real cast in 64527 confirmed only one chosen target. The probes now use a creature and a nonland creature as separate, overlapping requirements to permit choosing one creature twice or two different creatures.
