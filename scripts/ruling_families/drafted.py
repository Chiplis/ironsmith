"""In-game consequences of player-specific draft records."""

_GROUPS = {
    "Aether Searcher": ("search", {843, 844, 845, 847, 849}),
    "Smuggler Captain": ("search", {60347}),
    "Cogwork Tracker": ("tracker", {12201, 12202, 12203, 12205}),
    "Cogwork Grinder": ("counters", {12191, 12192}),
    "Custodi Peacekeeper": ("power", {14885, 14886}),
    "Lurking Automaton": ("counters", {39982, 39983}),
    "Pyretic Hunter": ("counters", {50956, 50957}),
    "Garbage Fire": ("damage", {25879, 25880}),
    "Regicide": ("colors", set(range(52872, 52877))),
    "Noble Banneret": ("banner", {45640, 45641}),
    "Spy Kit": ("banner", {62114, 62115}),
    "Paliano, the High City": ("mana", {47856}),
    "Animus of Predation": ("animus", {2490, 2492}),
    "Arcane Savant": ("savant", set(range(3007, 3012))),
    "Volatile Chimera": ("chimera", set(range(73669, 73673))),
    "Caller of the Untamed": ("caller", {9479}),
}


def select(row, card):
    group = _GROUPS.get(row["card"])
    if group and row["id"] in group[1]:
        return group[0]
