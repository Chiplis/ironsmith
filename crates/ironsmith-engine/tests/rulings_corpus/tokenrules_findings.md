# Simultaneous Role attachments

All 35 wave 4 `shared:simultaneous_roles` checks failed, including Asinine Antics (r3906) and Besotted Knight (r6178). These are 35 applications of one shared test. The fixture uses the named card as a source and creates two Monster Roles in one instruction on the only creature. It bypasses the card's own ability and any token doubler.

Both tokens were attached to the correct host before state-based actions. Exactly one survived. Reversing the controller's object and order choices still left the higher-ID token in both runs. Wizards allows either token to survive. Wave 3 independently passed 34 `newest` and 34 `other` Role controls for sequential attachments and different controllers.

In `src/rules/state_based.rs`, `check_role_sbas_with_view` sorts by attachment timestamp (falling back to entry timestamp), then object ID, and keeps the last Role. The simultaneous creation path in this test does not provide a way to choose the relative order. Investigate the timestamp assignment during simultaneous attachment. Preserve the newest Role rule for sequential attachments.

Reproduce with `python3 scripts/rulings_corpus.py --family tokenrules --id 3906 --out output/role-repro`.
