#!/usr/bin/env python3
"""Leave-one-out evaluation for "a model writes the card IR directly".

Every card the deterministic compiler handles is a free test case: hide the
card, show the model its nearest neighbours (text + compiler IR), ask for the
hidden card's IR, and compare with what the compiler really produced.

  prepare --out DIR [--n 40] [--k 4] [--seed 1] [--batch 8]
      samples held-out cards, retrieves neighbours, dumps IR with
      target/debug/examples/ir_probe, writes DIR/tasks.json, DIR/truth.json and
      DIR/batch_*.md prompts. Predictions go to DIR/pred/<id>.json.
  score --out DIR
      scores DIR/pred against truth, next to a copy-the-nearest-neighbour baseline.
  selftest --out DIR
      inflates the compact form of every dumped compiler IR back to full wire IR,
      loads it in the engine and checks nothing was lost.
  engine --out DIR
      inflates DIR/pred, materializes each prediction in the engine and compares
      its rendered text and re-encoded IR with the compiler's.

The model-facing IR is a compact form of the wire IR: the printed-card header
and fields derivable from the rest are dropped, as are null/empty values.
"""
import argparse, collections, json, math, os, random, re, subprocess, sys

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PROBE = os.path.join(REPO, "target/release/examples/ir_probe")
if not os.path.exists(PROBE):  # release is the intended binary; debug only until it is built
    PROBE = os.path.join(REPO, "target/debug/examples/ir_probe")
# Header comes from metadata lines, not rules text; the rest is derived from the IR itself.
DROP_TOP = {"card", "canonical_text", "ability_labels"}
DROP_ANY = {"flattened_default_effects", "trigger_definition"}


def words(text):
    return re.findall(r"[a-z0-9+/{}'-]+", text.lower())


def features(text):
    w = words(text)
    return set(w) | {a + " " + b for a, b in zip(w, w[1:])}


def masked_text(card):
    text = card.get("oracle_text") or ""
    name = card["name"]
    for n in {name, name.split(",")[0]}:
        text = text.replace(n, "~")
    return re.sub(r"\([^)]*\)", "", text).strip()


def load_corpus():
    cards = json.load(open(os.path.join(REPO, "cards.json")))
    seen, out = set(), []
    for c in cards:
        if c.get("layout") != "normal" or not (c.get("oracle_text") or "").strip():
            continue
        if c["name"] in seen:
            continue
        seen.add(c["name"])
        out.append({"name": c["name"], "type_line": c.get("type_line") or "", "text": masked_text(c)})
    return [c for c in out if c["text"]]


def dump_ir(names):
    out = subprocess.run([PROBE, "dump-batch"], input="\n".join(names) + "\n",
                         capture_output=True, text=True, cwd=REPO, timeout=3600)
    rows = {}
    for line in out.stdout.splitlines():
        if line.startswith("{"):
            row = json.loads(line)
            rows[row["name"].lower()] = row
    return rows


def walk(v, fn):
    if isinstance(v, dict):
        for k, x in v.items():
            fn(k, x)
            walk(x, fn)
    elif isinstance(v, list):
        for x in v:
            walk(x, fn)


def tristate_keys(irs):
    """Keys seen as both null and false are Option<bool>; false is meaningful there."""
    seen = collections.defaultdict(set)
    for ir in irs:
        walk(ir, lambda k, x: seen[k].add(repr(x)) if x is None or x is False else None)
    return {k for k, vals in seen.items() if len(vals) == 2}


def optional_keys(fulls):
    """Per object context, the keys the compiler sometimes omits.

    Different struct types can share a context, so "absent somewhere" is not enough. A key counts
    as optional only when two objects were seen whose key sets differ by exactly that key.
    """
    keysets = collections.defaultdict(set)

    def go(v, ctx):
        if isinstance(v, dict):
            ks = frozenset(v)
            for c in (ctx, ctx[-1:]):
                keysets[c].add(ks)
            for k, x in v.items():
                go(x, ctx_step(ctx, k, v))
        elif isinstance(v, list):
            for x in v:
                go(x, ctx)

    for full in fulls:
        go(full, ("<root>",))
    return {c: {k for ks in sets for k in ks if ks - {k} in sets} for c, sets in keysets.items()}


def optional_false_keys(fulls, optional):
    """Optional keys that also appear as `false`: there `false` is a value ("must not ..."),
    not a default, so it has to survive compaction."""
    keep = set()

    def go(v, ctx):
        if isinstance(v, dict):
            for k, x in v.items():
                if x is False and k in optional.get(ctx, ()):
                    keep.add(k)
                go(x, ctx_step(ctx, k, v))
        elif isinstance(v, list):
            for x in v:
                go(x, ctx)

    for full in fulls:
        go(full, ("<root>",))
    return keep


def compact(v, tri, top=True):
    if isinstance(v, dict):
        out = {}
        for k, x in v.items():
            if k in DROP_ANY or (top and k in DROP_TOP):
                continue
            x = compact(x, tri, False)
            if x is None or x == [] or x == {} or (x is False and k not in tri):
                continue
            out[k] = x
        return out
    if isinstance(v, list):
        return [compact(x, tri, False) for x in v]
    return v


SPAN_TAG = re.compile(r"_l\d+_s\d+_e\d+")


def normalize(v):
    """Remove values no model can know: runtime card ids and source-span tag suffixes.

    Span-suffixed helper tags are alpha-renamed in order of first appearance, so two
    IRs agree when they link the same effects, whatever the character offsets were.
    """
    names, hashes = {}, {}

    def rename(text):
        return SPAN_TAG.sub(lambda m: names.setdefault(m.group(0), f"_span{len(names)}"), text)

    def go(x):
        if isinstance(x, dict):
            return {k: go(y) for k, y in x.items() if not (k == "id" and isinstance(y, int))}
        if isinstance(x, list):
            # 32-byte identity stamps are content hashes: keep which ones are equal, not their bytes.
            if len(x) == 32 and all(isinstance(y, int) and not isinstance(y, bool) for y in x):
                return hashes.setdefault(tuple(x), f"<hash{len(hashes)}>")
            return [go(y) for y in x]
        return rename(x) if isinstance(x, str) else x

    return go(v)


def leaves(v, path=""):
    if isinstance(v, dict):
        if not v:
            yield (path, "{}")
        for k, x in v.items():
            yield from leaves(x, f"{path}.{k}")
    elif isinstance(v, list):
        if not v:
            yield (path, "[]")
        for i, x in enumerate(v):
            yield from leaves(x, f"{path}[{i}]")
    else:
        yield (path, json.dumps(v))


def f1(pred, truth):
    p, t = collections.Counter(leaves(pred)), collections.Counter(leaves(truth))
    hit = sum((p & t).values())
    if not p or not t:
        return 1.0 if p == t else 0.0
    return 2 * hit / (sum(p.values()) + sum(t.values()))


# ---- inflation: compact IR -> full wire IR --------------------------------------
# The wire types have no schema and most fields are required, so the field
# defaults are learned from the compiler's own dumps: for every object context,
# which keys exist and what value they hold when the compact form omits them.

def ctx_step(ctx, key, parent):
    if key == "payload" and isinstance(parent.get("kind"), str):
        key = "payload:" + parent["kind"]
    return (ctx + (key,))[-2:]


def prunable(value, key, tri):
    c = compact(value, tri, False)
    return c is None or c == [] or c == {} or (c is False and key not in tri)


def learn_defaults(fulls, tri, optional=None):
    stats = collections.defaultdict(lambda: collections.defaultdict(collections.Counter))
    constants = collections.defaultdict(lambda: collections.defaultdict(collections.Counter))

    def go(v, ctx):
        if isinstance(v, dict):
            if isinstance(v.get("kind"), str) and "payload" in v and prunable(v["payload"], "payload", tri):
                # an effect whose whole payload is default: remember its shape per kind
                stats[EFFECT_PAYLOAD][v["kind"]][json.dumps(v["payload"], sort_keys=True)] += 1
            for k, x in v.items():
                if prunable(x, k, tri):
                    for c in (ctx, ctx[-1:]):
                        stats[c][k][json.dumps(x, sort_keys=True)] += 1
                else:
                    # a small constant the compiler always writes (0, "Effective", true) is a
                    # default too; larger values are content and are never filled in
                    text = json.dumps(x, sort_keys=True) if not isinstance(x, (dict, list)) else None
                    for c in (ctx, ctx[-1:]):
                        if text is not None and len(text) <= 40:
                            constants[c][k][text] += 1
                        stats[c][k]  # the key exists in this context
                go(x, ctx_step(ctx, k, v))
        elif isinstance(v, list):
            for x in v:
                go(x, ctx)

    for full in fulls:
        go(full, ("<root>",))
    def default(c, k, cnt):
        # an optional key's absence is its unset state: never fill it in
        if optional and c != EFFECT_PAYLOAD and k in optional.get(c, ()):
            return MISSING
        if cnt:
            return json.loads(cnt.most_common(1)[0][0])
        const = constants[c][k]
        if const:
            value, n = const.most_common(1)[0]
            # only a clearly dominant constant is a default; otherwise the field is content
            if n >= 0.9 * sum(const.values()) and n >= 20:
                return json.loads(value)
        return MISSING

    return {c: {k: default(c, k, cnt) for k, cnt in keys.items()} for c, keys in stats.items()}


EFFECT_PAYLOAD = ("<effect-payload>",)
MISSING = "\u0000missing"  # a plain value, so cached defaults survive pickling


def inflate(v, defaults, tri, ctx=("<root>",)):
    if isinstance(v, dict):
        out = {k: inflate(x, defaults, tri, ctx_step(ctx, k, v)) for k, x in v.items()}
        if isinstance(out.get("kind"), str) and "payload" not in out:
            default = defaults.get(EFFECT_PAYLOAD, {}).get(out["kind"], MISSING)
            out["payload"] = {} if default == MISSING else default
        known = defaults.get(ctx) or defaults.get(ctx[-1:]) or {}
        # {"Variant": ...} is an externally tagged enum, not a struct: it takes no extra keys.
        if len(v) == 1 and next(iter(v))[:1].isupper():
            known = {}
        for k, default in known.items():
            if k in out or default == MISSING:
                continue
            out[k] = None if k in tri else default
        if isinstance(out.get("segments"), list) and "flattened_default_effects" in known:
            out["flattened_default_effects"] = [e for seg in out["segments"] if isinstance(seg, dict)
                                                for e in (seg.get("default_effects") or [])]
        return out
    if isinstance(v, list):
        return [inflate(x, defaults, tri, ctx) for x in v]
    return v


def with_header(body, full):
    out = dict(body)
    for k in DROP_TOP:
        out[k] = full[k]
    return out


def load_batch(rows):
    out = subprocess.run([PROBE, "load-batch"], input="\n".join(json.dumps(r) for r in rows) + "\n",
                         capture_output=True, text=True, cwd=REPO, timeout=3600)
    return {r["id"]: r for r in (json.loads(l) for l in out.stdout.splitlines() if l.startswith("{"))}


def full_pool(args):
    """Full wire IR for every card the run used (tasks and neighbours), cached."""
    path = os.path.join(args.out, "ir_full.jsonl")
    if not os.path.exists(path):
        tasks = json.load(open(os.path.join(args.out, "tasks.json")))
        names = sorted({t["name"] for t in tasks} | {n["name"] for t in tasks for n in t["neighbours"]})
        print(f"dumping full IR for {len(names)} cards...", file=sys.stderr)
        rows = dump_ir(names)
        with open(path, "w") as f:
            for r in rows.values():
                if "ir" in r:
                    f.write(json.dumps({"name": r["name"], "ir": r["ir"]}) + "\n")
    pool = {}
    for line in open(path):
        r = json.loads(line)
        pool[r["name"].lower()] = r["ir"]
    return pool


def comparable(full, tri):
    return normalize(compact(full, tri))


def selftest(args):
    pool = full_pool(args)
    tri = tristate_keys(pool.values())
    names = sorted(pool)
    held = names[::5]  # learn on four fifths, test on the rest
    seen = set(held)
    defaults = learn_defaults([pool[n] for n in names if n not in seen], tri)
    rows = [{"id": n, "ir": with_header(inflate(compact(pool[n], tri), defaults, tri), pool[n])} for n in held]
    res = load_batch(rows)
    stages = collections.Counter(res.get(n, {}).get("stage", "no-output") for n in held)
    same = sum(1 for n in held if res.get(n, {}).get("stage") == "ok"
               and comparable(res[n]["ir"], tri) == comparable(pool[n], tri))
    print(f"held-out compiler IRs {len(held)}: stages {dict(stages)}; lossless after reload {same}")
    errs = collections.Counter(re.sub(r"at line.*|`[^`]*`", "", res[n]["error"])[:90]
                               for n in held if res.get(n, {}).get("stage") not in ("ok", None))
    for e, c in errs.most_common(8):
        print(f"  {c:>4}  {e}")


def engine(args):
    pool = full_pool(args)
    tri = tristate_keys(pool.values())
    defaults = learn_defaults(pool.values(), tri)
    tasks = json.load(open(os.path.join(args.out, "tasks.json")))
    rows, gold = [], {}
    for t in tasks:
        full = pool.get(t["name"].lower())
        path = os.path.join(args.out, "pred", t["id"] + ".json")
        if full is None or not os.path.exists(path):
            continue
        try:
            pred = json.load(open(path))
        except ValueError:
            continue
        gold[t["id"]] = full
        rows.append({"id": t["id"], "ir": with_header(inflate(pred, defaults, tri), full) if isinstance(pred, dict) else pred})
        rows.append({"id": t["id"] + ":gold", "ir": with_header(inflate(compact(full, tri), defaults, tri), full)})
    res = load_batch(rows)
    n = len(gold)
    stages, text_same, exact, gold_ok = collections.Counter(), 0, 0, 0
    detail = []
    for tid, full in gold.items():
        p, g = res.get(tid, {"stage": "no-output"}), res.get(tid + ":gold", {"stage": "no-output"})
        stages[p["stage"]] += 1
        gold_ok += g["stage"] == "ok"
        ok = p["stage"] == "ok" and g["stage"] == "ok"
        t_same = ok and p["audit"] == g["audit"]
        e_same = ok and comparable(p["ir"], tri) == comparable(g["ir"], tri)
        text_same += t_same
        exact += e_same
        detail.append({"id": tid, "stage": p["stage"], "text_same": bool(t_same), "engine_exact": bool(e_same),
                       "error": p.get("error", "")[:200]})
    print(f"predictions {n}; reference IR reloads {gold_ok}")
    print(f"  loads in engine      {stages['ok']:>4} ({stages['ok']/n:.1%})   failures: " +
          ", ".join(f"{k} {v}" for k, v in stages.items() if k != "ok"))
    print(f"  same rendered rules  {text_same:>4} ({text_same/n:.1%})")
    print(f"  same IR after reload {exact:>4} ({exact/n:.1%})")
    errs = collections.Counter(re.sub(r"at line.*|`[^`]*`", "", d["error"])[:80] for d in detail if d["stage"] != "ok")
    for e, c in errs.most_common(8):
        print(f"  {c:>4}  {e}")
    json.dump(detail, open(os.path.join(args.out, "engine.json"), "w"), indent=1)


def card_text(parse_input):
    return "\n".join(l for l in parse_input.split("\n") if not l.startswith("First printed set:"))


def prepare(args):
    os.makedirs(os.path.join(args.out, "pred"), exist_ok=True)
    corpus = load_corpus()
    feats = [features(c["type_line"] + " . " + c["text"]) for c in corpus]
    df = collections.Counter(f for fs in feats for f in fs)
    n = len(corpus)
    idf = {f: math.log(n / d) for f, d in df.items()}
    norm = [math.sqrt(sum(idf[f] ** 2 for f in fs)) or 1.0 for fs in feats]
    index = collections.defaultdict(list)
    for i, fs in enumerate(feats):
        for f in fs:
            if df[f] < 3000:
                index[f].append(i)

    rng = random.Random(args.seed)
    tests = rng.sample(range(n), args.n)
    neighbours = {}
    for t in tests:
        scores = collections.Counter()
        for f in feats[t]:
            for j in index.get(f, ()):
                scores[j] += idf[f] ** 2
        ranked = sorted(((s / (norm[t] * norm[j]), j) for j, s in scores.items()
                         if j != t and corpus[j]["text"] != corpus[t]["text"]), reverse=True)
        neighbours[t] = ranked[: args.k + 3]

    need = sorted({corpus[t]["name"] for t in tests} | {corpus[j]["name"] for r in neighbours.values() for _, j in r})
    print(f"dumping IR for {len(need)} cards...", file=sys.stderr)
    rows = dump_ir(need)
    ok = {k: r for k, r in rows.items() if "ir" in r}
    tri = tristate_keys(r["ir"] for r in ok.values())

    tasks, truth = [], {}
    for idx, t in enumerate(tests):
        row = ok.get(corpus[t]["name"].lower())
        if not row:
            continue
        near = []
        for sim, j in neighbours[t]:
            nrow = ok.get(corpus[j]["name"].lower())
            if nrow and len(near) < args.k:
                near.append({"name": corpus[j]["name"], "similarity": round(sim, 3),
                             "card": card_text(nrow["parse_input"]), "ir": compact(nrow["ir"], tri)})
        tid = f"c{idx:03d}"
        tasks.append({"id": tid, "name": corpus[t]["name"], "card": card_text(row["parse_input"]), "neighbours": near})
        truth[tid] = compact(row["ir"], tri)
    json.dump(tasks, open(os.path.join(args.out, "tasks.json"), "w"), indent=1)
    json.dump(truth, open(os.path.join(args.out, "truth.json"), "w"), indent=1)

    for b in range(0, len(tasks), args.batch):
        chunk = tasks[b : b + args.batch]
        parts = [PROMPT.format(pred=os.path.join(args.out, "pred"))]
        for task in chunk:
            parts.append(f"\n\n=================== TASK {task['id']} ===================\nCARD TO ENCODE:\n{task['card']}\n")
            for i, nb in enumerate(task["neighbours"], 1):
                parts.append(f"\n--- example {i} (similarity {nb['similarity']}) ---\n{nb['card']}\nIR:\n{json.dumps(nb['ir'], separators=(',', ':'))}\n")
        open(os.path.join(args.out, f"batch_{b // args.batch:02d}.md"), "w").write("".join(parts))
    print(f"{len(tasks)} tasks, {math.ceil(len(tasks) / args.batch)} batches -> {args.out}", file=sys.stderr)


PROMPT = """You write compiled IR for Magic: The Gathering cards.

For each TASK below you get one card (metadata lines, then its rules text) and a few
similar cards with the IR a deterministic compiler produced for them. Write the IR the
same compiler would produce for the task card. The IR is a JSON object covering only the
rules text (abilities, spell_effect, alternative_casts, optional_costs, additional_cost, ...);
the printed header (name, cost, types, P/T) is NOT part of it. Null, empty and false-by-default
fields are omitted, so emit only fields that carry a value, following the examples' conventions
exactly (field names, enum spellings, nesting, tags, labels, surface fields).

There is no schema beyond the examples. Do not use any tool except writing your answers:
no reading source code, no running programs, no searching. Answer from the examples alone.

Write one file per task: {pred}/<TASK id>.json containing ONLY the JSON object.
Then reply with one line per task: "<id> <confidence 0-1>".
"""


def score(args):
    tasks = json.load(open(os.path.join(args.out, "tasks.json")))
    truth = json.load(open(os.path.join(args.out, "truth.json")))
    rows = []
    for task in tasks:
        tid, gold = task["id"], normalize(truth[task["id"]])
        near = task["neighbours"]
        base = normalize(near[0]["ir"]) if near else {}
        path = os.path.join(args.out, "pred", tid + ".json")
        pred, status = None, "missing"
        if os.path.exists(path):
            try:
                pred, status = normalize(json.load(open(path))), "ok"
            except ValueError:
                status = "invalid-json"
        rows.append({
            "id": tid, "name": task["name"], "sim": near[0]["similarity"] if near else 0.0,
            "leaves": sum(1 for _ in leaves(gold)), "status": status,
            "exact": pred == gold, "f1": f1(pred, gold) if pred is not None else 0.0,
            "base_exact": base == gold, "base_f1": f1(base, gold),
        })
    done = [r for r in rows if r["status"] != "missing"]

    def line(label, rs):
        if not rs:
            return
        m = len(rs)
        print(f"{label:<28} n={m:<3} model exact {sum(r['exact'] for r in rs)/m:5.1%}  F1 {sum(r['f1'] for r in rs)/m:.3f}"
              f"   | copy-nearest exact {sum(r['base_exact'] for r in rs)/m:5.1%}  F1 {sum(r['base_f1'] for r in rs)/m:.3f}")

    print(f"tasks {len(rows)}, predictions {len(done)}, invalid JSON {sum(r['status']=='invalid-json' for r in rows)}")
    line("all", done)
    for lo, hi in ((0.0, 0.5), (0.5, 0.8), (0.8, 1.01)):
        line(f"nearest sim {lo:.1f}-{min(hi,1.0):.1f}", [r for r in done if lo <= r["sim"] < hi])
    for lo, hi, lab in ((0, 15, "small IR (<15 leaves)"), (15, 50, "medium (15-49)"), (50, 10**9, "large (50+)")):
        line(lab, [r for r in done if lo <= r["leaves"] < hi])
    if args.verbose:
        for r in sorted(done, key=lambda r: r["f1"]):
            print(f"  {r['id']} {'=' if r['exact'] else ' '} f1 {r['f1']:.2f} base {r['base_f1']:.2f} sim {r['sim']:.2f} leaves {r['leaves']:<4} {r['name']}")
    json.dump(rows, open(os.path.join(args.out, "scores.json"), "w"), indent=1)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("mode", choices=["prepare", "score", "selftest", "engine"])
    ap.add_argument("--out", required=True)
    ap.add_argument("--n", type=int, default=40)
    ap.add_argument("--k", type=int, default=4)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--batch", type=int, default=8)
    ap.add_argument("--verbose", action="store_true")
    a = ap.parse_args()
    {"prepare": prepare, "score": score, "selftest": selftest, "engine": engine}[a.mode](a)
