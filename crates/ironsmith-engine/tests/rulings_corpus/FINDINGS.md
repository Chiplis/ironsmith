# Ironsmith ruling audit · December 27, 2026

See the [focused fixes and verification](FIXES.md) for the follow-up. The counts below describe the original audit.

The first fixes I would prioritize are the two engine crashes, then the cases that create extra resources or make an illegal spell available. The IDs below are row numbers in the frozen Wizards export joined to Ironsmith. Use the [runner instructions](README.md) to reproduce them. The [generated overview](../../../../output/rulings-report/overview.md) includes every failing family and the [offline search](../../../../output/rulings-report/checks.html) shows the underlying text and diagnostics.

## Coverage and repeatability

Of 80,829 distinct Wizards records in the snapshot, 77,053 matched 19,597 local Oracle IDs. The other 3,776 had no local card. All matched records have at least one executed check, including 48,401 rows whose exact wording occurs on multiple cards. The run used 530 native families, the two 500-case pilots and 508 web-session checks. The final ledger incorporates focused reruns of four revised families and a separate set of 672 physical-card controls.

| Outcome | Card–ruling pairs |
| --- | ---: |
| Passed the tested behavior | 73,278 |
| At least one assertion failed | 3,054 |
| Non-gameplay note | 670 |
| Empty text or apparent subject mismatch | 17 |
| Unsupported interaction | 34 |

The failures span 2,136 cards. Of those failed pairs, 93 only failed on older wording. The totals include 8,969 pairs with shared-mechanic evidence only. Of the 19,597 cards, 41 had only controls or limitations, so the run could not establish a gameplay verdict for those cards. Unsupported cases include draft decisions, companion ordering, infinite quantities and a legacy planeswalker rule.

All 3,111 failing assertions failed again. The [native replay](../../../../output/rulings-report/replay.jsonl) reversed the order and used two workers. Of 3,110 failures, 3,109 had identical diagnostic strings. The only difference for Triumph of Saint Katherine (69854) was the printed order of map entries. The remaining failure, [Splash Portal](../../../../output/rulings-report/splash-replay.txt), reproduced separately in the complex pilot. These counts describe checks, not distinct defects.

## Crashes and repeated decisions

| Ruling | What the engine did | Evidence |
| --- | --- | --- |
| 15883 · Death’s Approach | Querying a creature’s modified stats overflowed the stack, even with 256 MiB available. The crash report shows a cycle through continuous characteristic calculation and counting. | [Isolated process and stack trace analysis](staticbuff_findings.md) |
| 3406, 3411, 28223, 42094, 42195, 42788, 42799 · Meld | Argoth, Graf Rats, Midnight Scavengers, the Mimic Vat setup and Mishra reproduced an out-of-bounds access during a zone change. The fallback in `events/zones/zone_change.rs` tried index 1 on a one-element result. The panic prevented later assertions, including Mimic Vat’s imprint behavior. | [Argoth](aldere_findings.md), [Graf Rats](hollyb_findings.md), [Midnight Scavengers](kelpf_findings.md), [Mishra](laurela_findings.md) |
| 50117–50119 · Primal Surge | After accepting the first creature, the engine offered another decision without exiling the next card. A bounded chooser caught the repeat. Declining also produced the wrong sequence. | [Choice trace](primal_findings.md) |

## Resources, casting and payment

| Ruling | Reproduction and expected behavior | Evidence |
| --- | --- | --- |
| 2858 · Powerstone | One activation produced two colorless mana. It should produce one. The token specifies output in two places. The same controlled activation is used across many reminder rulings. | [Mana production](manaeffects_findings.md) |
| 1739 · Plot, 22 · Airbend | Both the free plotted cast and the fixed {2} airbend cast reached the stack with X equal to one. Both require X equal to zero. The plot test uses Stonecoil Serpent and first checks timing restrictions. | [Plot](plot_findings.md), [Airbend](detain_findings.md) |
| 1625 · Alive // Well | A free cast from hand offered either half alone but omitted fuse. A second setup grants the cast with an Expertise spell. | [Choices](otherface_findings.md), [Expertise](identity_findings.md) |
| 1826, 7399 · Adventure | A free instant-or-sorcery cast left the stack empty for Bone Offering and Claim Territory. Both passed with the broader nonland filter. A plain spell of the selected type passed the narrower filter. | [Paired controls](adventure_findings.md) |
| 2074 · At the Door | An Adventure spell triggered a check for a spell that has an Adventure. These are different characteristics. An ordinary sorcery did not trigger it. | [Subtype filters](otherface_findings.md) |
| 29315 · Guile | After declining the immediate cast of a countered spell, the player could still cast it from exile in a later main phase. The one-time opportunity should have expired. | [Permission lifetime](negation_findings.md) |
| 29990 · Harvest Wurm | The Wurm survived when the player accepted an impossible payment. With no basic land to return, its trigger must sacrifice it. Two fixtures independently reproduced this. | [Unless costs](consume_findings.md) |
| 66975 · The Fugitive Doctor | The two split-card routes required four mana available. Fire left two unspent while Ice used all four. Both should pay the fixed flashback cost of {2}{R}{G}. | [Payment controls](reede_findings.md) |

## Resolving effects and tracking objects

| Ruling | Reproduction and expected behavior | Evidence |
| --- | --- | --- |
| 40422–40423 · Mairsil, the Pretender | A granted Prototype Portal ability created a token without its own imprint. The Izzet Chemister ability put Izzet Chemister itself on the stack when Opt was the only spell it had exiled. | [Linked abilities](relics_findings.md), [Portal control](imprint_findings.md) |
| 8269 · Branching Bolt | Choosing the modes in reverse order dealt zero to both targets. Each should take three. Check the association between target slots and the modes reordered into printed order. | [Mode order](season_findings.md) |
| 18263 · Dragonspark Reactor | Giving only the targeted player hexproof after activation also spared the legal creature target. That creature should still take three. The both-legal case passed. | [Partial resolution](locks_findings.md) |
| 13160 · Contested Game Ball | Three simultaneous hits to one player queued three triggers. The artifact should trigger once for the group. | [Combat damage](strikehit_findings.md) |
| 25770 · Galvanizing Tenor | After one attacked opponent left the game, attacking another yielded only one target slot. The first attack still counts this turn. | [Multiplayer history](strikehit_findings.md) |
| 61873 · Splash Portal | Exiling a Bird token drew one card. The token cannot return to satisfy the draw condition. | [Pilot](../complex_rulings/README.md) |
| 224 · Devoid | The colorless effect stopped applying in ante. This repeated across the family. The exposure is limited to that zone. | [Zone comparison](devoid_findings.md) |

## How to read the evidence

The follow-up review checked fixtures against the ruling, legal actions, target choices and engine paths. Some assertions only establish that a prerequisite failed. A failed setup does not establish a later rules violation. Repeating an assertion establishes reproducibility, while controls and inspection support the diagnosis. The family notes preserve earlier investigations and may describe tests subsequently corrected. Use the most recent ledger for current results.

Treat shared witnesses as one mechanism tested under multiple ruling records. For example, a Powerstone token test establishes what tapping that token does. It does not establish that every card creates its Powerstone correctly. A passing assertion can also leave other clauses, UI behavior or interactions untested.

The report retains older rulings that contradict later text. Examples include modal double-faced transformation, the activation timing of Odyssey Eggs, and Deranged Assistant's mill cost. Their assertion results remain visible for review. Missing text, wrong subjects, printing trivia and unavailable decisions are separately labeled.
