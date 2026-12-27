# Complex interaction rulings

The second pilot covers **500 additional Wizards ruling texts on 358 Oracle IDs**.
The original and second suites share [the fixture loader](../rulings/support.rs)
and the [December 27 snapshot](../rulings/README.md). The runner rejects repeated
IDs and comments, ignoring whitespace, case and punctuation. Different comments
can describe the same rule, or different aspects of one card.

Ten parallel authors selected cases with observable interactions. Five other
reviewers each checked two groups. Expected outcomes are written in Rust.
The [fixture index](pilot.jsonl) preserves the associated ruling, card input,
Oracle ID, and date for each local test number.

## Run from the repository root

```sh
python3 scripts/rulings_pilot.py --complex
python3 scripts/rulings_pilot.py --complex --check-against output/wotc-rulings.jsonl
cargo test -p ironsmith-engine --test complex_rulings -- --include-ignored
cargo test -p ironsmith-engine --test complex_rulings -- --include-ignored --exact blink::r61873
```

The first command runs offline and writes `output/complex_rulings-pilot.jsonl`.
The second also checks the fixture against the local cards.json and the output
of `python3 scripts/sync_rulings.py`. The runner returns a nonzero status if
any case fails or goes missing. The report includes the failing assertion.

## What the scenarios exercise

Each group has 50 ruling texts. The cases test a specific part of the ruling
and may begin with targets, modes, or payments already selected. For example,
spell-copy tests put the original spell or ability on the stack, then resolve
the copier. A passing scenario does not certify every step of casting the card.

| Group | Interactions |
| --- | --- |
| [blink](blink.rs) | Identity, ownership, attachments, counters, tokens and delayed returns |
| [control](control.rs) | Control changes, exchanges, durations and effect recipients |
| [copy](copy.rs) | Copiable values, nested copies, counters, Auras and shroud |
| [damage](damage.rs) | Replacement order, prevention, redirection and damage attribution |
| [fizzle](fizzle.rs) | Partial and total target loss after announcement |
| [layers](layers.rs) | Timestamps, reattachment, ability removal and power/toughness changes |
| [linked](linked.rs) | Exile duration, multiple sources and removal in response |
| [lki](lki.rs) | Characteristics of objects after moving between zones |
| [replace](replace.rs) | Stacking token and counter replacements, choice of order and entry events |
| [spellcopy](spellcopy.rs) | Copied X, modes, targets, controller, source and event delivery |

## December 27, 2026 results

The complete run took 141.36 seconds of debug test time. All 500 ran,
499 passed and Splash Portal failed. The original suite also passed 500/500
after the shared harness change.

## Splash Portal, r61873

The [July 26, 2024 ruling](pilot.jsonl#L425) says a qualifying token that
cannot return does not earn a card. [The test](blink.rs#L514) resolves the
compiled spell against four otherwise equivalent creatures.

| Target | Expected draw | Observed draw |
| --- | ---: | ---: |
| Nontoken Bird | 1 | 1 |
| Nontoken Human | 0 | 0 |
| Human token | 0 | 0 |
| Bird token | 0 | 1 |

The Bird token is gone when the assertion fails. One hypothesis is that
[the tagging fallback](../../src/effects/composition/tagging_runtime.rs#L536)
preserves the token’s previous characteristics even though the return failed.
[The subsequent condition](../../src/condition_eval.rs#L5645) can then match
the Bird subtype. This explanation has not been confirmed by tracing.

The pilot runner explicitly includes the known failure. Ordinary Cargo runs
skip this one test to keep unrelated builds usable. Remove its ignore
annotation when the engine passes all four branches.
