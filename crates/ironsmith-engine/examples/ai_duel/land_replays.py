"""Anonymous mana choices from 17Lands Traditional Draft via TrevorJS, CC BY 4.0.

All model inputs precede the recorded land drop. The result of a game is
never loaded. End-of-turn observations only check consistency of the menu.
"""

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path


KEY = ["draft_id", "build_index", "match_number", "game_number"]


def cards(s):
    return s.split("|") if s else []


def checked(path, expected):
    with path.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != expected:
            raise ValueError(f"source digest mismatch for {path.name}")
    return path


def read(path):
    return json.loads(path.read_text())


def menu(before, board, row):
    play = cards(row["lands_played"])
    draws = cards(row["cards_drawn"])
    if (
        len(play) != 1
        or len(draws) != int(row["turn"] > 1 or not row["on_play"])
        or row["cards_tutored"]
        or row["cards_discarded"]
    ):
        return None
    if Counter(board + play) != Counter(cards(row["eot_user_lands_in_play"])):
        return None
    hand = before + draws
    spent = play + cards(row["creatures_cast"]) + cards(row["non_creatures_cast"])
    if play[0] not in hand or Counter(hand) != Counter(
        spent + cards(row["eot_user_cards_in_hand"])
    ):
        return None
    return sorted(hand), play[0]


def project(code, source, tables, out):
    import polars as pl

    data = read(source / "sources.json")["downloads"]
    path = lambda suffix: checked(
        tables / f"{code}-{suffix}.parquet", data[f"{code}-{suffix}.parquet"]["sha256"]
    )
    turns = checked(
        source / f"{code}-turns.parquet",
        read(source / f"{code}-choices.json")["turns_sha256"],
    )
    lookup = read(source / f"{code}-map.json")
    definitions = read(source / f"{code}-input.json")["cards"]
    features = read(source / f"{code}-features.json")
    names = sorted(set(definitions) & set(features))
    indices = {n: i for i, n in enumerate(names)}
    lands = {i for i, n in enumerate(names) if features[n].get("type.land")}
    meta = (
        pl.scan_parquet(path("games"))
        .filter(
            (pl.col("game_number") == 1)
            & (pl.col("user_n_games_bucket") >= 100)
            & (pl.col("user_game_win_rate_bucket") >= 0.60)
        )
        .select(KEY + ["on_play", "opening_hand"])
    )
    decks = (
        pl.scan_parquet(path("deck"))
        .filter((pl.col("game_number") == 1) & (pl.col("deck") > 0))
        .join(meta.select(KEY), on=KEY, how="inner")
        .select(KEY + ["card", "deck"])
        .collect()
    )
    by_game = {}
    for draft, b, m, g, card, copies in decks.iter_rows():
        by_game.setdefault((draft, b, m, g), []).extend(
            [indices.get(card, -1)] * copies
        )
    fields = [
        "turn",
        "side",
        "lands_played",
        "cards_drawn",
        "cards_tutored",
        "cards_discarded",
        "creatures_cast",
        "non_creatures_cast",
        "eot_user_cards_in_hand",
        "eot_user_lands_in_play",
    ]
    turns = (
        pl.scan_parquet(turns)
        .filter((pl.col("game_number") == 1) & (pl.col("turn") <= 4))
        .select(KEY + fields)
        .join(meta, on=KEY, how="inner")
        .sort(KEY + ["turn", "side"])
        .collect()
    )
    drafts = {}
    lists = {}
    rows = []
    stats = Counter()
    previous = {}
    for row in turns.iter_rows(named=True):
        k = tuple(row[col] for col in KEY)
        t = row["turn"]
        if row["side"] == "oppo":
            previous[k, t] = (
                cards(row["eot_user_cards_in_hand"]),
                cards(row["eot_user_lands_in_play"]),
            )
            continue
        if row["side"] != "user":
            continue
        stats["turns"] += 1
        prev = (
            (cards(row["opening_hand"]), [])
            if t == 1 and row["on_play"]
            else previous.get((k, t - int(row["on_play"])))
        )
        if prev is None:
            continue
        prior, field = prev
        choice = menu(prior, field, row)
        if choice is None:
            continue
        stats["reconciled"] += 1
        hand, played = choice
        to_index = lambda c: indices.get(lookup.get(c), -1)
        held = sorted(map(to_index, hand))
        board = sorted(map(to_index, field))
        target = to_index(played)
        if -1 in held + board or target not in lands or not set(board) <= lands:
            continue
        options = sorted(lands.intersection(held))
        if len(options) < 2:
            continue
        stats["choices"] += 1
        deck = tuple(sorted(by_game.get(k, [])))
        if -1 in deck or len(deck) != 40 or (Counter(held + board) - Counter(deck)):
            continue
        di = lists.setdefault(deck, len(lists))
        draft = drafts.setdefault(k[0], len(drafts))
        rows.append([di, held, board, options, options.index(target), draft, t])
    stats["menus"] = len(rows)
    stats["drafts"] = len(drafts)
    stats["decks"] = len(lists)
    print(code, stats, flush=True)
    result = dict(
        code=code,
        counts=stats,
        cards=[[n, definitions[n]] for n in names],
        decks=list(lists),
        rows=rows,
    )
    (out / f"{code}.json").write_text(json.dumps(result, separators=(",", ":")))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("source", type=Path)
    p.add_argument("tables", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("codes", nargs="+", choices=["FDN", "BLB", "DSK"])
    args = p.parse_args()
    args.output.mkdir(exist_ok=True)
    for code in args.codes:
        project(code, args.source, args.tables, args.output)
