#!/usr/bin/env python3
"""Training cards generated from the IR side: mutate real card IR within the schema, keep what
the engine loads, and let the engine render each one to rules text. Unlike recombining rules
lines, this can reach constructions the parser has never accepted.

  ir_mutate_cards.py --corpus C --test T/tasks.json [--dev U/tasks.json] --n 20000 --out mut.jsonl
"""
import argparse
import collections
import copy
import json
import os
import random
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ir_local_model as M  # noqa: E402
import ir_loo_eval as E  # noqa: E402
import ir_loo_lines as L  # noqa: E402
import ir_neural_model as N  # noqa: E402

SELF_KEYS = {"ThisPermanentType", "FullName", "ShortName"}
SUBTREES = ("filter", "spell_filter", "target", "trigger", "condition", "count", "amount", "duration",
            "player", "zone", "restriction", "mana_cost", "total_cost")


def free_text(v, key=""):
    """Does the IR carry rules-text fragments? Those would go stale under mutation."""
    if isinstance(v, dict):
        return any(free_text(x, k) for k, x in v.items())
    if isinstance(v, list):
        return any(free_text(x, key) for x in v)
    return isinstance(v, str) and " " in v and key not in SELF_KEYS


def presentation(key):
    """Fields that record how the card worded something, not what it does."""
    return "surface" in key or key in ("label", "display", "source_text", "presentation_label")


def is_effect(v):
    return isinstance(v, dict) and isinstance(v.get("kind"), str) and "payload" in v and len(v) == 2


def sites(ir):
    """Every place a mutation can apply -> [(kind, container, key or index, context)]"""
    out = []

    def go(v, parent_key, holder, at):
        if is_effect(v) and isinstance(holder, list):
            out.append(("effect", holder, at, parent_key))
        if isinstance(v, dict):
            for k, x in v.items():
                if presentation(k):
                    continue
                if k in SUBTREES and isinstance(x, (dict, str)):
                    out.append(("subtree", v, k, k))
                elif isinstance(x, (str, bool)) or (isinstance(x, int) and abs(x) < 20):
                    if not (isinstance(x, str) and " " in x):
                        out.append(("scalar", v, k, (parent_key, k)))
                go(x, k, v, k)
        elif isinstance(v, list):
            for i, x in enumerate(v):
                go(x, parent_key, v, i)

    go(ir, "", None, None)
    return out


def learn_pools(cards):
    pools = collections.defaultdict(collections.Counter)
    for c in cards:
        for kind, holder, at, ctx in sites(c["ir"]):
            pools[(kind, ctx if kind != "effect" else c["kind"])][json.dumps(holder[at], sort_keys=True)] += 1
    # a value seen once in a position is as likely an accident as a choice
    return {k: [v for v, n in c.items() if n >= 2] for k, c in pools.items()}


def mutate(card, pools, rng):
    """-> (mutated IR, description) or None"""
    ir = copy.deepcopy(card["ir"])
    notes = []
    for _ in range(rng.choice((1, 1, 2))):
        places = sites(ir)
        if not places:
            return None
        kind, holder, at, ctx = rng.choice(places)
        pool = pools.get((kind, ctx if kind != "effect" else card["kind"]), [])
        old = json.dumps(holder[at], sort_keys=True)
        options = [v for v in pool if v != old]
        if not options:
            continue
        new = rng.choice(options)
        holder[at] = json.loads(new)
        notes.append(f"{kind} {ctx}: {old[:400]} -> {new[:400]}")
    return (ir, notes) if notes else None


def plausibility(text, seen):
    """Share of the text's word trigrams that occur in real rules text."""
    w = re.findall(r"[a-z']+|[^\sa-z']", text.lower())
    grams = list(zip(w, w[1:], w[2:]))
    return sum(g in seen for g in grams) / len(grams) if grams else 0.0


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--corpus", required=True)
    ap.add_argument("--test", required=True)
    ap.add_argument("--dev")
    ap.add_argument("--dev-n", type=int, default=500)
    ap.add_argument("--n", type=int, default=20000)
    ap.add_argument("--seed", type=int, default=0)
    ap.add_argument("--min-plausible", type=float, default=0.8)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    corpus = L.Corpus(a.corpus)
    held, dev_names = N.splits(a)
    usable = []
    for c in corpus.cards:
        low = c["name"].lower()
        if low in held or low in dev_names:
            continue
        c["ir"] = M.canonical(c["ir"])
        c["kind"] = M.card_kind(c["card_text"])
        usable.append(c)
    pools = learn_pools(usable)
    sources = [c for c in usable if not free_text(c["ir"]) and " // " not in c["card_text"]]
    seen = set()
    for c in usable:
        for line in L.card_lines(c["card_text"]):
            w = re.findall(r"[a-z']+|[^\sa-z']", L.mask_name(line, c["name"]).lower())
            seen.update(zip(w, w[1:], w[2:]))
    print(f"{len(sources)} source cards, {len(pools)} mutation pools", file=sys.stderr, flush=True)
    rng, why, texts = random.Random(a.seed), collections.Counter(), set()
    with open(a.out, "w") as f:
        for start in range(0, a.n, 4000):  # the engine's replies are large; work in chunks
            batch, meta, originals = [], {}, set()
            for i in range(start, min(a.n, start + 4000)):
                card = rng.choice(sources)
                got = mutate(card, pools, rng)
                if got is None:
                    continue
                ir, notes = got
                body = E.inflate(ir, corpus.defaults, corpus.tri)
                body["card"], body["canonical_text"] = card["header"], ""
                body["ability_labels"] = [""] * len(body.get("abilities") or [])
                batch.append({"id": f"m{i}", "ir": body})
                meta[f"m{i}"] = (card, notes)
                if card["name"] not in originals:
                    originals.add(card["name"])
                    batch.append({"id": "o:" + card["name"], "ir": L.inflate_pred(corpus, card["name"], card["ir"])})
            res = E.load_batch(batch)
            for mid, (card, notes) in meta.items():
                r, o = res.get(mid, {}), res.get("o:" + card["name"], {})
                if r.get("stage") != "ok":
                    why["engine rejects"] += 1
                    continue
                if o.get("stage") != "ok" or r["audit"] == o["audit"]:
                    why["rendering unchanged"] += 1
                    continue
                score = plausibility(L.mask_name(r["audit"], card["name"]), seen)
                if score < a.min_plausible:
                    why["unnatural wording"] += 1
                    continue
                header = [l for l in card["card_text"].split("\n") if M.META.match(l)]
                text = "\n".join(header + r["audit"].split("\n"))
                if text in texts:
                    why["duplicate"] += 1
                    continue
                texts.add(text)
                f.write(json.dumps({"name": card["name"], "card_text": text, "sources": [card["name"]], "notes": notes,
                                    "orig_text": card["card_text"],
                                    "plausible": round(score, 3), "labels": [], "canonical": "",
                                    "ir": E.compact(r["ir"], corpus.tri)}) + "\n")
                why["kept"] += 1
            print(f"  {min(a.n, start + 4000)}/{a.n}: " + ", ".join(f"{k} {v}" for k, v in why.most_common()),
                  file=sys.stderr, flush=True)
    print(", ".join(f"{k} {v}" for k, v in why.most_common()))


if __name__ == "__main__":
    main()
