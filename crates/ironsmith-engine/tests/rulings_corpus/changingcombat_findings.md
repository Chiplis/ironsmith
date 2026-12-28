## Conditional attacks with defender

Wave21b confirmed two failures at the initial legal attack declaration. Both cards were correctly barred before boosting power. Both had summoning sickness cleared, combat state refreshed, and the following power checks passed before the game rejected the declaration with "Creature cannot attack" at changingcombat.rs in start.

| Ruling | Condition demonstrated before declaring |
|---|---|
| 8688 Bristlepack Sentry | Another creature controlled by the attacker had at least 4 power |
| 36086 Karsus Depthguard | The attacker had at least 5 power |

Both should be able to attack. Neither reached the later check for continuing to attack when the boost ends. Inspect the conditional grant of CanAttackAsThoughNoDefender and the defender check in rules/combat.rs. The same error in both cases may have one underlying cause.

The four earlier diagnostics for 9025, 31457, 35587, and 54023 cleared in wave21b after the fixtures supplied actual sacrifice, face-up, draw and counter events.
