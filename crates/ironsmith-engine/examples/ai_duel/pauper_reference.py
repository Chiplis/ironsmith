"""Shared audit of named Pauper matchups and public cast history."""

from collections import Counter
from pilot_pairs import check, schedule


def compare_panel(
    data, rows, first, *, pilot_names, required, source, kept, games, matches, cards
):
    """Require a full home/away comparison against each named archetype."""
    decks = data["decks"]
    expected = {s: tuple(pair) for pair, s in schedule(data, first, len(matches))}
    pilots = {i for i, _ in expected.values()}
    if any(d["format"] != "pauper" or sum(d["main"].values()) != 60 for d in decks):
        raise ValueError("expected complete Pauper main decks")
    if any(
        decks[i]["name"] not in pilot_names
        or not all(decks[i]["main"].get(n, 0) > 0 for n in required)
        for i in pilots
    ):
        raise ValueError("unexpected pilot list")
    if any(
        {decks[j]["name"] for i, j in expected.values() if i == pilot} != set(matches)
        for pilot in pilots
    ):
        raise ValueError("incomplete opponent coverage")
    totals = {k: Counter() for k in matches}
    counts = {k: Counter() for k in cards}
    for row in rows:
        check(row)
        i, j = row["pair"]
        if expected.pop(row["seed"], None) != (i, j):
            raise ValueError("unexpected or duplicate schedule")
        d = decks[j]
        key = d["name"]
        if key not in matches or not all(
            d["main"].get(n, 0) > 0 for n in matches[key][0]
        ):
            raise ValueError("opponent not matched")
        for ix, g in enumerate(row["games"]):
            p = ix // 2
            arm = "base" if ix % 2 == 0 else "new"
            if g["winner"] is None:
                raise ValueError("missing winner")
            win = int(p == g["winner"])
            ev = g["events"][p]
            if ev.get("missing_cast_history"):
                raise ValueError("incomplete cast history")
            totals[key].update({arm + "_games": 1, arm + "_wins": win})
            for tag, cnt in counts.items():
                if tag not in ev:
                    continue
                if type(ev[tag]) != int or ev[tag] != 1:
                    raise ValueError("invalid presence flag")
                cnt.update({arm + "_games": 1, arm + "_wins": win})
    if expected or any(
        t[k + "_games"] != 2 * len(pilots)
        for t in totals.values()
        for k in ["base", "new"]
    ):
        raise ValueError("incomplete opponent panel")
    return dict(
        source=source,
        pilots=len(pilots),
        human_openers=dict(kept=kept, games=games),
        matchups={
            k: dict(
                human_label=n, human_match_wins=w, human_match_losses=l, ai=totals[k]
            )
            for k, (_, n, w, l) in matches.items()
        },
        cards={
            n: dict(
                human_cast_played=count,
                human_conditional_win_percent=pct,
                ai=counts[tag],
            )
            for tag, (n, count, pct) in cards.items()
        },
    )
