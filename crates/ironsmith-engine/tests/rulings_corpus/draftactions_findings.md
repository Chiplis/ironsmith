# Revealing a draft pick incorrectly requires a public note

The wave 12e `draftactions` run recorded 8 failures, 21 unsupported scenarios and 1 pass. All eight failures reproduce one draft validation defect across three cards. They stop on the first draft step with `draft card 1 requires public noted information`. Each player submits a valid current pack ID and neither submits a note. The failing pick belongs to the subject in the first player's freshly opened pack.

| Subject | Ruling IDs | What should happen |
| --- | --- | --- |
| Cogwork Spy | 12199, 12200 | Reveal the Spy. Its optional inspection concerns a later pick from this pack. There is nothing to record on this pick. |
| Lore Seeker | 39598–39601 | Reveal the Seeker. Adding a booster is optional and happens after drafting it. |
| Spire Phantasm | 61716, 61717 | Reveal the Phantasm. Guessing concerns the next draft from this pack. In 61716 each pack holds one card, so no guess occurs and drafting should progress to the next round. |

In [conspiracy.rs](../../src/game_state/conspiracy.rs#L90), `is_revealed_and_noted` checks only `DraftRule.revealed`. [The pick handler](../../src/game_state/conspiracy.rs#L346) computes the passing seat for Cogwork Tracker but otherwise requires a nonempty public note for **every** reveal. It checks for a color choice only after requiring the string. Reveal-only picks should succeed without a fabricated note. Preserve explicit note requirements for cards that actually collect data.

Cogwork Tracker 12204 passes with the engine recording the passing seat automatically. The face-up Cogwork Grinder cases reach the missing removal decision. These controls distinguish the reveal gate from a general inability to draft.

Seven of the eight failures also need currently unavailable draft decisions to complete their rulings. Only 61716 needs no follow-up action. The 21 other unsupported scenarios reach missing actions such as removal, inspection, redistribution or trades. The run provides no evidence of how any unimplemented action would resolve. Keep these results separate from the eight rejected picks.
