# Batched reveals for Verified consultations

"Reveal cards from the top of your library until ..." (Demonic Consultation,
Spoils of the Vault, Hermit Druid) used to cost one signed action per hidden
card in Verified mode. Each action needed a reveal-token round trip, a quorum
vote and a manual click by the library owner. The engine also replayed the
whole resolution once per card, three times per seat.

## Flow

When a consultation (reveal, exile or mill) reaches a card whose identity is
still private, the library owner gets up to two prompts
(`crates/ironsmith-engine/src/effects/verified_consult.rs`):

1. **Peek offer** (yes/no). Offered only when
   `GameState::verified_consult_peek_candidates` allows it
   (`crates/ironsmith-engine/src/game_state/verified_consult.rs`):
   - at least two library cards that nobody is recorded as knowing;
   - every other private library card is known to everyone who would see the
     peek (the owner, and whoever controls them). Otherwise the peek would
     name it by elimination against the decklist;
   - no top-of-library reveal could apply.

   Known and public cards may sit anywhere in the library.

   On yes, the owner privately views those cards. This is an ordinary
   owner-only private view (`ViewCardsContext::audit_only`, so no panel
   opens). Peers hand out its reveal tokens because their own replay of the
   answer shows the view, and the transport fetches them in one batch.
2. **Reveal a run** (select objects, public reveal policy). The candidates
   are the private cards from the current card down. The prompt carries
   `suggested_count`: the earliest point the consultation could stop given
   the deciding engine's knowledge (a card it cannot see counts as a match).
   After a peek that is exactly the hit. Without one it is the guaranteed
   minimum (one card for "until X", n cards for "until n X").

   The owner client sends the suggestion automatically
   (`web/ui/src/lib/automatic-hand-reveal.js`). The public openings reuse the
   tokens cached by the peek, so they cost no network round trip.

Every peer checks the answer:
- it must be a run from the top;
- the consultation must stop on its last card;
- otherwise it is rejected, like any illegal answer.

So an owner cannot reveal past the stopping point.

After a peek, the peeked cards still hidden in the library are re-randomized
with `GameState::shuffle_library_retaining_positions`: every other card is
set aside, the rest go through one ordinary library shuffle, and each kept
card goes back to its exact index (the same shape as CR 701.24g's retained
placements in `shuffle_player_library`). A Verified shuffle epoch is keyed by
the set of participating ciphertexts (`expected_inputs`,
`web/ui/src/lib/ziffle-private-epochs.js`), not by library positions, so the
kept cards need not form a top run. The re-randomization:
- keeps every other card in place, with its recorded knowledge;
- is not a shuffle under the rules: no event, no triggers.

The owner leaves the resolution knowing only what a paper game allows: which
cards remain, which a decklist already tells them, but not their order.

### Exile and mill consultations

Exile and mill consultations (Tasha's Hideous Laughter, Dream Harvest,
Helm of Obedience, cascade-style "exile until" programs, Ripple) batch the
same way: before a step moves a private top card, the next run is opened
publicly, and the moves then run on known identities.

Before this, those moves ran on placeholders. A placeholder never matches, so
the submitter's preview exiled or milled the whole library and asked to open
every card publicly (`prepare_preview_public_move_openings`): the whole
library was disclosed.

A moved card can end the process early or reorder the library, so a run is
shorter than for a reveal:
- it ends at a card the deciding engine cannot see, and at a card that is the
  source of a zone-change replacement (a self-replacement such as "shuffle it
  into its owner's library instead"). Without a peek, every run is one card.
- while a zone-change replacement from a public source could apply (or the
  spell carries its own), there is no peek and the run is limited to one
  card. Only public sources count, so every peer takes the same branch.

The end check compares the opened cards with the library cards the process
went on to consult (attempted moves included), not with the cards that
arrived: a milled card that Rest in Peace exiles still counts.

Tainted Pact-style "you may" processes keep their card-by-card flow: each card
carries a choice.

## Known limits

- Exiling or milling the rest afterwards ("exile all other cards revealed
  this way") is still one zone-change event per card. While the owner's hand
  holds a private card, each event opens the owner's Verified hand-reveal
  window ("You may reveal cards with a casting permission for this event",
  `effects/player/hand_event_reveals.rs`). A 10-card reveal followed by
  "put the rest into your graveyard" opened 11 windows.

  Since 2026-11-29 that window opens only for owners whose open decklist may
  hold a card with an event-linked hand-reveal cast (unknown names count),
  or while the board could grant one (`GameState::hand_event_reveal_may_apply`,
  set at match setup by `hidden_hand_event_reveal_players_for_setup`). In
  practice almost no deck qualifies, so the windows are gone. Matches without
  open decklists keep one window per event. Grouping a mass move into one
  event would need "the rest" moved as one simultaneous action; today it is
  lowered to a per-card `ForEachTagged` iteration, each its own instruction
  boundary.

- A revealed card with a reveal-action offer ("you may exile this revealed
  card") is decided by an owner who peeked and already knows the cards still
  to come. That knowledge is erased afterwards, but it exists during the
  decision.
- A private card that only another player knows (not the owner) blocks the
  peek, wherever it sits.
- With a public zone-change replacement on the board (Rest in Peace, Leyline
  of the Void), exile and mill consultations open one card per answer, even
  where the replacement could not touch the move.

## Benchmark

`cargo run -p ironsmith-verifier-ziffle --release --example consult_batch_benchmark -- 60`
measures the ziffle costs natively and models the transport at a 60 ms RTT.
`cargo test -p ironsmith-web-session --lib verified_consult_engine_replay_benchmark -- --ignored --nocapture`
measures the engine replay work.

Measured 2026-11-29 (60 ms RTT, native crypto; the machine was busy):

| library | seats | revealed | card by card | batched | speedup |
|--:|--:|--:|--:|--:|--:|
| 60 | 2 | 3 | 366 ms | 600 ms | 0.6x |
| 60 | 2 | 7 | 853 ms | 586 ms | 1.5x |
| 60 | 2 | 30 | 3.7 s | 502 ms | 7.3x |
| 60 | 2 | 60 (whole library) | 7.3 s | 323 ms | 22.6x |
| 60 | 4 | 30 | 3.8 s | 1.1 s | 3.4x |
| 99 | 4 | 99 | 12.3 s | 775 ms | 15.9x |

Engine replay work for one seat (debug build, reveal until the bottom card):

| library | card by card | batched |
|--:|--:|--:|
| 20 | 161 ms, 21 answers | 52 ms, 2 answers |
| 40 | 572 ms, 41 answers | 103 ms, 2 answers |
| 60 | 1.33 s, 61 answers | 164 ms, 2 answers |

Each seat pays the replay about three times per answer. The crossover is
around 8 to 10 revealed cards. Below it, the
re-randomization ceremony costs more than it saves, but by at most about
0.25 s, while a long reveal saves seconds. So the peek is accepted
automatically: the owner's client answers the offer unasked
(`verifiedConsultPeekCommand`), and so does an automated player. The offer
stays a decision only because it is the owner-signed answer that fetches the
peek's reveal tokens. Above it, batching wins by
roughly 3x to 23x, most when the whole library is revealed (no ceremony).

In the browser (two peers, Demonic Consultation naming a card not in the
deck, 47 to 48 revealed cards, Vite dev build, headless Chromium on the Metal
GPU), measured 2026-12-03 with `web/ui/tests/tmp-consult-reveal-profile.mjs`:

| | peek submission | reveal submission | peek prompt to both peers done |
|--|--:|--:|--:|
| before | 9.3 s | 36.4 s | 55.8 s |
| phase strip fix | 4.0 s | 11.6 s | 20.5 s |
| inspector preview throttle | 2.8 s | 7.2 s | 13.2 s |

Two fixes made the difference:
- **Phase strip.** Its legend measurement forced several full-board layouts
  on every render (24 s of `getBoundingClientRect` during one reveal).
- **Inspector preview.** `previewAuditOpeningInInspector` ran once per
  opened card. Each run updated `peerWait` and set a new game state. In
  Verified that state goes through the optimistic runtime, which copies the
  runtime savepoint and publishes a fresh snapshot. That snapshot then
  triggers the hand-cost and priority analyses, which set state again. One
  card cost about three full app renders plus several worker calls: 524
  context renders across the peek and reveal. The preview now shows at most
  one card every 250 ms (`INSPECTOR_PREVIEW_INTERVAL_MS`), which brings that
  down to 134 renders.

What remains is spread over about 3,000 small serial worker calls per seat
(hidden-card metadata lookups, `getHiddenCardState` dumps, one
`revealHiddenPosition` per card). The worker itself is busy only about 2.4 s
of that; the rest is round trips and main-thread work between them. Batching
those calls would mean restructuring the per-opening verification loops.

Profile with a hardware GPU: the default headless shell rasterizes in
software, and its frame commits stalled the main thread five to ten times
longer.
