# Face-down review, wave 17b

- 70081 Tunnel Tipster triggered on a Serra Angel that entered face up and was turned face down afterward. The revised negative control drains the entry event before changing the face, ensuring the distinct events have been processed.
- 21620 Etrata generated one trigger from a combat damage event but the opponent's card was not on the battlefield afterward. The visibility assertions were not reached. Retest with full combat damage execution before concluding there is a cloak failure. There is no evidence of a visibility leak.
