# Manual tuning against the six-format UI default

The reference is the [sixth checkpoint](CARD_VALUE.md) preserved in
`card-value.json`. Each trial uses both decks with the controllers exchanged,
the same shuffle seed and London mulligans. A win counts only when the
candidate wins the game. The gate was 58 outright wins in 96 scheduled
games. No candidate qualified. The UI now uses the strongest candidate on the
fresh panels, with `card-value-tuned.json` and manual bit 4.

| Trial | Development W–L–timeout | Fresh panel W–L–timeout | Scheduled wins |
| --- | --- | --- | --- |
| [Tempo](manual-tempo-dev.tsv) | 18–18–0 | [43–51–2](manual-tempo-test.tsv) with mana changes | 44.8% |
| [Board pressure](manual-pressure-dev.tsv) | 15–19–2 | — | — |
| [Forge decisions](manual-combat-dev.tsv) | 16–16–4 | — | — |
| [Card values](manual-values-dev.tsv) | 19–17–0 | [50–43–3](manual-values-test.tsv) | 52.1% |
| [Reader fallback](manual-fallback-dev.tsv) | 21–15–0 | [42–53–1](manual-fallback-test.tsv) | 43.8% |

The 36 development games used the same deals each time. Each of the three
independent panels used eight new lists in each of Pauper, Standard, Pioneer,
Modern, Legacy and Vintage, with two rounds per list. No list repeats across
panels or overlaps the earlier training and evaluation pools. Archetypes
can recur. These are mainboard games. Wall-clock timeouts can vary by machine.

## Evidence from losses

The sixth checkpoint originally lost 43 games to build 11. All 29 losses
that originally took less than 60 seconds were replayed with menu logging.
The winners matched. This sample underrepresents long games. Passing
with an option available can be correct, especially for responses.
Among logged decisions with multiple options, the losing pilot proposed
passing 615 times without a recorded search score. These include multiple
priority windows in the same turn.

* In 480000050, Madness Burn passed with Lava Dart available on multiple turns.
* In 480000052, Collected Company took Elvish Mystic and stopped while
  Enduring Innocence remained available.
* In 480000086, Jund Sacrifice played its first land on turn 1 and
  its second on turn 7. This motivated changing one-land keeps.
* In the first new test, 580000040 diverged immediately on both players'
  land drops. In 580000076 the candidate cast Moon-Circuit Hacker on
  turn 5 while the reference waited. The candidate lost both seats in
  both pairs. Divergence does not prove causality.

The second panel kept the original mana and casting policy. The manual
values increase the relative importance of combat power and specific
engines such as The One Ring and Psychic Frog. The search can accept a
smaller gain after three independent samples. On the 46 complete pairs,
the candidate won both games five times, split 39 pairs and lost both
twice. The paired 95% bootstrap interval was 47.8–58.7%. One extra win
came from a partial pair. Even winning all three timeouts would miss
the target. The third panel allowed the reader to change unscored
decisions at 55% confidence. Its development gains did not transfer.

## Reproduce

Follow [DIVERSE.md](DIVERSE.md) to restore the pools and direct pilot.
From the repository root, with W pointing to that scratch directory, run

```sh
D=crates/ironsmith-engine/examples/ai_duel
P="$D/spellbench"
cargo build --release --locked -p ironsmith-engine --features compiler-bridge --example ai_duel
python3 -B "$P/manual_lands.py" "$W/ui115.json" "$W/manual-lands.json"
python3 -B "$P/manual_values.py" "$W/values.json"
python3 -B "$P/duels.py" "$W/values-test" --binary target/release/examples/ai_duel \
  --player ironsmith --manual 4 --candidate-cardvalue "$W/values.json" \
  --pool "$W/manual2.json" --v115 "$W/ui115.json" --first 590000000 \
  --panel --rounds 2 --london --timeout 600 --workers 3 --export "$W/values-test.tsv"
python3 -B "$P/manual_report.py" "$W/manual2.json" "$W/values-test.tsv" 590000000 2
```

Use fresh output directories and TSV paths. The reference assets and
candidate overrides are hashed separately in schedule.json. The manual
card file SHA-256 was `8dc7e7905e3dfa0ab2c71b80784df7dd097acbe51e4b4a1431cb1b6c41707aae`.
The default paired summary drops entire incomplete pairs. Use
`manual_report.py` for the scheduled denominator and individual wins.

| Panel | Seed | Flags | Additional arguments |
| --- | ---: | ---: | --- |
| manual1 | 580000000 | 15 | `--candidate-pilot "$W/manual-lands.json"` |
| manual2 | 590000000 | 4 | `--candidate-cardvalue "$W/values.json"` |
| manual3 | 600000000 | 4 | Same as manual2 plus `--reader-fallback 55` |

For development use dev.json, seed 570000000, one round, timeout 480.
Tempo used 7 with no pilot override. Pressure used 57 with the land
pilot. Combat used 449 without overrides. Values and fallback used
their corresponding test options.

The manual bits enable tempo rules (1), reduced card evaluation blend
(2), a lower search threshold (4), opening adjustments (8), Forge
choices (16), material and racing scores (32), Forge combat (64),
Forge targets (128) and scripted sequencing (256). The offline baseline leaves all bits off.
