## Trigger and entry checks

Wave 22b found Conquest Mission (12876) produced one token instead of two after it left with six quest counters. The five-counter control correctly produced one. Check how the token replacement reads the source's last known counters. Concord with the Kami (12701) did not deliver the expected draw or token count with an enchanted, equipped creature added in response. Added an attachment precondition and state refresh.

The Congregation at Dawn (12820) probe observed no ordering prompt. It now checks public selection and private library visibility separately before the missing prompt. The Concussive Bolt test now attempts a combat block against an actual attacking creature to check both existing and late blockers.

Other initial failures used a count that included the resolved sorcery, manual attack and counter triggers, or direct battlefield moves bypassing entry processing. Those fixtures have been revised pending rerun.
