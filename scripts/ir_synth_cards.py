#!/usr/bin/env python3
"""Synthetic training cards: rules lines from different real cards recombined under one header,
then compiled by the real compiler. Only cards it accepts are kept, so every pair is genuine
compiler output for a card that does not exist.

  ir_synth_cards.py --corpus C --test T/tasks.json [--dev U/tasks.json] --n 60000 --out synth.jsonl
"""
import argparse
import collections
import concurrent.futures
import json
import os
import random
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ir_local_model as M  # noqa: E402
import ir_loo_eval as E  # noqa: E402
import ir_loo_lines as L  # noqa: E402
import ir_neural_model as N  # noqa: E402

STRUCTURED = re.compile(r"\b(Saga|Class|Case|Room|Planeswalker|Battle|Leveler|Attraction|Dungeon)\b")
MAIN = ("Creature", "Instant", "Sorcery", "Land", "Artifact", "Enchantment")


def bucket(card_text):
    """Cards whose lines can be exchanged: same main type and same attachment kind."""
    m = re.search(r"^Type: (.*)$", card_text, re.M)
    if not m or STRUCTURED.search(m.group(1)) or " // " in card_text:
        return None
    main = next((t for t in MAIN if re.search(rf"\b{t}\b", m.group(1).split("—")[0])), None)
    if main is None:
        return None
    return main, tuple(x for x in ("Aura", "Equipment", "Vehicle") if re.search(rf"\b{x}\b", m.group(1)))


def split(card_text):
    header, rules = [], []
    for line in card_text.split("\n"):
        (header if M.META.match(line) else rules).append(line)
    # a line and its bullets travel together
    units = []
    for line in rules:
        if line.startswith("•") and units:
            units[-1] += "\n" + line
        elif line.strip():
            units.append(line)
    return header, units


def borrow(line, donor, name):
    """A donor's line reworded for a card called `name`, or None if it still names the donor."""
    out = line.replace(donor, name)
    for part in re.split(r"[ ,]+", donor):
        if len(part) > 3 and part[0].isupper() and part not in name and re.search(rf"\b{re.escape(part)}\b", out):
            return None
    return out


def generate(cards, n, seed):
    rng = random.Random(seed)
    pools = collections.defaultdict(list)
    for c in cards:
        b = bucket(c["card_text"])
        header, units = split(c["card_text"])
        if b and units and len(units) <= 5:
            pools[b].append((c["name"], header, units))
    flat = [(b, x) for b, xs in pools.items() if len(xs) >= 20 for x in xs]
    seen, rows = {c["card_text"] for c in cards}, []
    tries = 0
    while len(rows) < n and tries < n * 20:
        tries += 1
        b, (name, header, units) = rng.choice(flat)
        units, sources = list(units), [name]
        for _ in range(rng.choice((1, 1, 1, 2))):
            op = rng.choice(("replace", "replace", "add", "add", "drop"))
            if op == "drop":
                if len(units) > 1:
                    units.pop(rng.randrange(len(units)))
                continue
            donor, _, theirs = rng.choice(pools[b])
            line = borrow(rng.choice(theirs), donor, name)
            if donor == name or line is None or line in units:
                continue
            sources.append(donor)
            if op == "replace":
                units[rng.randrange(len(units))] = line
            elif len(units) < 5:
                units.insert(rng.randrange(len(units) + 1), line)
        text = "\n".join(header + units)
        if len(sources) < 2 or text in seen:
            continue
        seen.add(text)
        rows.append({"id": f"s{len(rows):06d}", "name": name, "text": text, "sources": sources})
    return rows


def compile_chunk(rows):
    out = subprocess.run([E.PROBE, "compile-batch"], input="\n".join(json.dumps(r) for r in rows) + "\n",
                         capture_output=True, text=True, cwd=E.REPO, timeout=7200)
    return [json.loads(l) for l in out.stdout.splitlines() if l.startswith("{")]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--corpus", required=True)
    ap.add_argument("--test", required=True)
    ap.add_argument("--dev")
    ap.add_argument("--dev-n", type=int, default=500)
    ap.add_argument("--n", type=int, default=60000)
    ap.add_argument("--seed", type=int, default=0)
    ap.add_argument("--jobs", type=int, default=6)
    ap.add_argument("--out", required=True)
    ap.add_argument("--resume", action="store_true")
    a = ap.parse_args()
    corpus = L.Corpus(a.corpus)
    held, dev_names = N.splits(a)
    usable = [c for c in corpus.cards if c["name"].lower() not in held and c["name"].lower() not in dev_names]
    rows = generate(usable, a.n, a.seed)
    print(f"{len(rows)} candidates from {len(usable)} cards", file=sys.stderr, flush=True)
    done = set()
    if a.resume and os.path.exists(a.out):  # generation is deterministic; skip what is already compiled
        done = {json.loads(l)["card_text"] for l in open(a.out)}
        rows = [r for r in rows if r["text"] not in done]
        print(f"resuming: {len(done)} already compiled, {len(rows)} left", file=sys.stderr, flush=True)
    by_id = {r["id"]: r for r in rows}
    size = 500
    kept = errors = 0
    with open(a.out, "a" if done else "w") as f, concurrent.futures.ThreadPoolExecutor(a.jobs) as pool:
        for done in pool.map(compile_chunk, [rows[i:i + size] for i in range(0, len(rows), size)]):
            for r in done:
                if "ir" not in r:
                    errors += 1
                    continue
                src, ir = by_id[r["id"]], r["ir"]
                f.write(json.dumps({
                    "name": src["name"], "card_text": src["text"], "sources": src["sources"],
                    "labels": ir.get("ability_labels") or [], "canonical": ir.get("canonical_text") or "",
                    "ir": E.compact(ir, corpus.tri)}) + "\n")
                kept += 1
            print(f"  compiled {kept}, rejected {errors}", file=sys.stderr, flush=True)
    print(f"kept {kept} of {len(rows)} ({errors} rejected by the compiler)")


if __name__ == "__main__":
    main()
