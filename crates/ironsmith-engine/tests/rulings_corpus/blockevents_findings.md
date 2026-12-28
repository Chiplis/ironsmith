Wave 14a observations

- 5308 and 33003 each queued zero triggers after a single legal block. Barreling Attack was applied before blockers and Infiltration Lens was attached to the attacking creature. Check delayed trigger handling and attachment references in block declarations. The two-blocker control was not reached.
- 42601 and 42603 Mirror Shield queued the expected trigger against a deathtouch blocker, but the attacker did not register as blocked after resolution and state-based actions. A more specific assertion now distinguishes attacker removal from loss of blocked status.
- Retest 6912 Blindblast with a card available to draw. An empty library previously introduced a loss condition when checking lethal damage.
