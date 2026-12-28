## Wave 21c turn history

Three failures in 39 checks suggest distinct history problems.

- 29464 Gyome, Master Chef. Two nontoken creatures entered and died on a fresh turn, with one unrelated token on the battlefield. After the end step trigger resolved there were three permanents instead of four. Check counting of departed creatures versus tokens. Added pre-trigger battlefield and graveyard checks.
- 64733 Swordsworn Cavalier initially lacked first strike as expected, but failed to gain it upon leaving and returning that turn. The separate-Knight control 64734 passed. Check whether entry history excludes previous incarnations with the same stable identity. Added an explicit object identity and state refresh check.
- 67969 Thought Sponge entered with two counters rather than three after the opponent who drew three cards left. Another opponent drew two. Added an all-opponents-present comparison to distinguish departed-player history from other errors.
