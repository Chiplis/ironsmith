## Redirection and prevention

Wave 15a, Kor Chant and Kor Dirge (37409–37414). Both target assignments were provided, the source chooser picked the lifelink dealer at resolution, and that dealer gained four life. The second target took zero of the four damage. The controls where the second target left or became an artifact worked. Inspect RedirectNextTimeDamageToSourceEffect and the chosen-source matcher's protected and destination bindings.

Acolyte's Reward (424) left three damage marked on the protected blocker despite three white pips. Vengeful Archon (72545) prevented three player damage, but the opponent remained at 20 instead of 17. The original dealer has lifelink, making the source of the follow-up damage observable. The compiled Archon program tests the prevention outcome immediately, before the prevention shield has prevented anything. Check PreventDamageEffect follow-up scheduling and preservation of the second target.

Pending rerun after fixture corrections for Ward of Piety, Karona's Zealot and Simulacrum. Their earlier failures are excluded from this assessment.
