#!/usr/bin/env python3
"""Per-ability retrieval pipeline for the IR leave-one-out evaluation.

Builds on ir_loo_eval.py. Instead of showing the model a few whole neighbour
cards, every rules line of the held-out card gets its own nearest
(rendered ability text -> ability IR) fragments from the whole corpus, and the
model can check its answer in the engine (load + render) before submitting.

  index   --corpus DIR                 compact the corpus dump, learn field defaults
  prepare --corpus DIR --out DIR --names FILE [--kline 3] [--kcard 2] [--batch 5]
  check   --corpus DIR --out DIR --id cNNN     load the prediction, print engine verdict + rendering
  search  --corpus DIR --out DIR --id cNNN (--text "rules wording" | --contains 'IR substring')
                                               more corpus fragments for the generator, on demand
  score   --corpus DIR --out DIR               exact / loads / same-text, plus the assemble baseline
"""
import argparse, collections, glob, json, math, os, pickle, re, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ir_loo_eval as E

SPELL_KEYS = ("spell_effect",)


def unreminded(text):
    return re.sub(r"\s*\([^)]*\)", "", text).strip()


def line_feats(text):
    w = E.words(text)
    return set(w) | {a + " " + b for a, b in zip(w, w[1:])}


def mask_name(text, name):
    """The card's own name and "this <type>" are the same referent; make them one token."""
    for n in sorted({name, name.split(",")[0], name.split(" // ")[0]}, key=len, reverse=True):
        if len(n) > 2:
            text = text.replace(n, "~")
    return re.sub(r"\b[Tt]his (creature|permanent|artifact|enchantment|land|spell|card|Aura|Equipment|Vehicle|Saga|planeswalker|battle|Class|Case|Room)\b", "~", text)


def rule_units(card_text):
    """Rules lines as the compiler groups them: a line and its "•" bullets are one ability."""
    units = []
    for line in card_lines(card_text):
        if line.startswith("•") and units:
            units[-1] += " " + line
        else:
            units.append(line)
    return units


def canon(text):
    return re.sub(r"[\s.]+$", "", re.sub(r"\s+", " ", text.lower()))


def card_lines(card_text):
    """Rules lines of a card: everything after the metadata header."""
    out = []
    for line in card_text.split("\n"):
        if re.match(r"^(Mana cost|Type|Power/Toughness|Loyalty|Defense|Color indicator|First printed set):", line):
            continue
        line = unreminded(line)
        if line:
            out.append(line)
    return out


def index(args):
    if args.frags_only:
        return write_frags(args)
    rows = []
    for path in sorted(glob.glob(os.path.join(args.corpus, "full_*.jsonl"))):
        for line in open(path):
            try:
                r = json.loads(line)
            except ValueError:
                continue
            if "ir" in r:
                rows.append(r)
    print(f"{len(rows)} compiled cards", file=sys.stderr)
    fulls = [r["ir"] for r in rows]
    optional = E.optional_keys(fulls)
    tri = E.tristate_keys(fulls) | E.optional_false_keys(fulls, optional)
    defaults = E.learn_defaults(fulls, tri, optional)
    cards = []
    for r in rows:
        ir = r["ir"]
        cards.append({
            "name": r["name"], "card_text": E.card_text(r["parse_input"]), "header": ir["card"],
            "labels": ir.get("ability_labels") or [], "canonical": ir.get("canonical_text") or "",
            "ir": E.compact(ir, tri),
        })
    pickle.dump({"tri": tri, "defaults": defaults, "cards": cards},
                open(os.path.join(args.corpus, "index.pkl"), "wb"))
    print(f"indexed {len(cards)} cards, {len(tri)} tristate keys", file=sys.stderr)
    write_frags(args)


CAMEL = re.compile(r"^[A-Z][A-Za-z0-9]+$")


def build_vocab(cards):
    """Schema vocabulary: every effect kind and enum variant name the compiler emits, with where
    it appears. Names only, taken from all cards, the way a grammar for the IR would list them."""
    vocab = collections.defaultdict(collections.Counter)

    def go(v, key):
        if isinstance(v, dict):
            if isinstance(v.get("kind"), str) and "payload" in v or (isinstance(v.get("kind"), str) and CAMEL.match(v["kind"]) and v["kind"].endswith("Effect")):
                vocab[v["kind"]]["effect kind"] += 1
            for k, x in v.items():
                if CAMEL.match(k):
                    vocab[k][f"variant under \"{key}\""] += 1
                go(x, k)
        elif isinstance(v, list):
            for x in v:
                go(x, key)
        elif isinstance(v, str) and CAMEL.match(v):
            vocab[v][f"value of \"{key}\""] += 1

    for c in cards:
        go(c["ir"], "<root>")
    return {name: dict(where) for name, where in vocab.items()}


def vocab(args):
    table = pickle.load(open(os.path.join(args.corpus, "vocab.pkl"), "rb"))
    words = [w.lower() for w in (args.like or "").split()]
    hits = sorted((n for n in table if all(w in n.lower() for w in words)), key=lambda n: (len(n), n))
    print(f"{len(hits)} schema names match; showing up to {args.k * 8}")
    for n in hits[: args.k * 8]:
        where = ", ".join(f"{w} x{c}" for w, c in sorted(table[n].items(), key=lambda kv: -kv[1])[:3])
        print(f"  {n}   ({where})")


def write_frags(args):
    corpus = Corpus(args.corpus)
    corpus.build_retrieval()
    pickle.dump(build_vocab(corpus.cards), open(os.path.join(args.corpus, "vocab.pkl"), "wb"))
    pickle.dump({"frags": [(ci, text, json.dumps(ir, separators=(",", ":"))) for ci, text, ir in corpus.frags],
                 "feats": corpus.ffeats, "idf": corpus.idf, "names": [c["name"] for c in corpus.cards]},
                open(os.path.join(args.corpus, "frags.pkl"), "wb"))
    print(f"{len(corpus.frags)} fragments", file=sys.stderr)


class Corpus:
    def __init__(self, path):
        d = pickle.load(open(os.path.join(path, "index.pkl"), "rb"))
        self.tri, self.defaults, self.cards = d["tri"], d["defaults"], d["cards"]
        self.by_name = {c["name"].lower(): i for i, c in enumerate(self.cards)}

    def build_retrieval(self):
        # fragment = one ability (label -> ability IR) or the spell body (text -> spell_effect IR)
        self.frags = []
        # the top-level fields most cards share are not evidence; anything else is (costs, casts, auras)
        self.plain_extras = collections.Counter(
            json.dumps({k: v for k, v in c["ir"].items() if k not in ("abilities", "spell_effect")}, sort_keys=True)
            for c in self.cards).most_common(1)[0][0]
        for ci, c in enumerate(self.cards):
            abilities = c["ir"].get("abilities") or []
            # one source line can lower to several abilities; they share its label
            groups = []
            for ai, label in enumerate(c["labels"]):
                if ai >= len(abilities):
                    break
                if groups and groups[-1][0] == label:
                    groups[-1][1].append(abilities[ai])
                else:
                    groups.append((label, [abilities[ai]]))
            for label, group in groups:
                self.frags.append((ci, label, {"abilities": group}))
            extras = {k: v for k, v in c["ir"].items() if k not in ("abilities", "spell_effect")}
            if json.dumps(extras, sort_keys=True) != self.plain_extras:
                self.frags.append((ci, " ".join(card_lines(c["card_text"])), {"top_level": extras}))
            if "spell_effect" in c["ir"]:
                spell_text = " ".join(l for l in c["canonical"].split("\n") if l not in set(c["labels"]))
                self.frags.append((ci, spell_text or c["canonical"], {"spell_effect": c["ir"]["spell_effect"]}))
        self.fmasked = [mask_name(f[1], self.cards[f[0]]["name"]) for f in self.frags]
        self.exact = collections.defaultdict(list)
        for i, text in enumerate(self.fmasked):
            self.exact[canon(text)].append(i)
        self.ffeats = [line_feats(t) for t in self.fmasked]
        df = collections.Counter(x for fs in self.ffeats for x in fs)
        n = len(self.frags)
        self.idf = {x: math.log(n / d) for x, d in df.items()}
        self.fnorm = [math.sqrt(sum(self.idf[x] ** 2 for x in fs)) or 1.0 for fs in self.ffeats]
        self.post = collections.defaultdict(list)
        for i, fs in enumerate(self.ffeats):
            for x in fs:
                if df[x] < 4000:
                    self.post[x].append(i)
        # whole-card retrieval
        self.cfeats = [line_feats(" . ".join(card_lines(c["card_text"]))) for c in self.cards]
        cdf = collections.Counter(x for fs in self.cfeats for x in fs)
        m = len(self.cards)
        self.cidf = {x: math.log(m / d) for x, d in cdf.items()}
        self.cnorm = [math.sqrt(sum(self.cidf[x] ** 2 for x in fs)) or 1.0 for fs in self.cfeats]
        self.cpost = collections.defaultdict(list)
        for i, fs in enumerate(self.cfeats):
            for x in fs:
                if cdf[x] < 3000:
                    self.cpost[x].append(i)
        self.rules_key = [" | ".join(card_lines(c["card_text"])).lower() for c in self.cards]

    def banned(self, ti):
        """The held-out card and any card with identical rules text (reprints under another name)."""
        key = self.rules_key[ti]
        return {i for i, k in enumerate(self.rules_key) if k == key}

    def near_frags(self, text, banned, k, name=""):
        text = mask_name(text, name)
        q = line_feats(text)
        qn = math.sqrt(sum(self.idf.get(x, 0) ** 2 for x in q)) or 1.0
        scores = collections.Counter()
        for x in q:
            for i in self.post.get(x, ()):
                scores[i] += self.idf[x] ** 2
        cands = [i for i, _ in scores.most_common(400)]
        # postings skip very common tokens; score the shortlist with the full cosine
        ranked = [(sum(self.idf[x] ** 2 for x in q & self.ffeats[i]) / (qn * self.fnorm[i]), i) for i in cands]
        ranked += [(1.0, i) for i in self.exact.get(canon(text), ())]
        ranked = sorted({i: s for s, i in sorted(ranked)}.items(), key=lambda kv: -kv[1])
        ranked = [(s, i) for i, s in ranked if self.frags[i][0] not in banned]
        out, seen = [], set()
        for sim, i in ranked:
            body = json.dumps(self.frags[i][2], sort_keys=True)
            if body in seen:
                continue
            seen.add(body)
            out.append((round(sim, 3), i))
            if len(out) == k:
                break
        return out

    def near_cards(self, ti, banned, k):
        q = self.cfeats[ti]
        scores = collections.Counter()
        for x in q:
            for i in self.cpost.get(x, ()):
                scores[i] += self.cidf[x] ** 2
        ranked = sorted(((s / (self.cnorm[ti] * self.cnorm[i]), i) for i, s in scores.items() if i not in banned),
                        reverse=True)
        return [(round(s, 3), i) for s, i in ranked[:k]]


PROMPT = """You write compiled IR for Magic: The Gathering cards. Exactness matters: the goal is to
reproduce, field for field, the IR a deterministic compiler produces for each card.

For each TASK you get one card (metadata lines, then rules text). The IR is one JSON object
covering only the rules text: top-level keys such as "abilities" (a list, one entry per
ability, in printed order), "spell_effect" (instants/sorceries), "additional_cost",
"alternative_casts", "optional_costs", "aura_attach_filter". The printed header (name, cost,
types, P/T) is not part of it. Null, empty and false-by-default fields are omitted.

Evidence per task:
  * PER-LINE EVIDENCE: for each rules line, the closest ability texts found on other cards with
    the exact IR fragment the compiler produced for that line ({{"abilities": [...]}} lists the
    entries that line contributes to "abilities", in order; {{"spell_effect": ...}} is the
    top-level spell body). A fragment with similarity near 1.0 is
    usually the answer for that line verbatim, apart from card-specific words (the card's own
    type in "this creature"-style surface fields, numbers, colors, subtypes).
  * WHOLE-CARD EXAMPLES: similar complete cards with their full IR, for overall shape, key order
    and the always-present top-level fields.
Method, per rules line:
  1. If a fragment has similarity 1.0 (or differs only in numbers/colors/types), adapt it minimally.
  2. Otherwise the line is NOT settled by the listed evidence. Run at least two searches before
     writing it: one with the whole clause, one with its most distinctive sub-clause (the trigger
     condition, the cost, the "unless/if/instead" rider, the keyword). The compiler often lowers
     the same English differently depending on the subject's shape ("Creatures you control ...",
     "Enchanted creature ...", "Creatures enchanted player controls ..."), so choose the construct
     from evidence with the SAME subject and clause shape, not merely the most shared words.
  3. For keywords and named mechanics (Flashback, Morph, Freerunning, Equip, Cycling, Visit, ...)
     search --contains '"<Name>' to see the exact top-level or ability shape the compiler uses.
  4. Whole-card shape matters too: for Auras, Equipment, Sagas, Attractions, modal spells and
     cards with additional or alternative costs, look at how a complete card of that kind is laid
     out (which top-level keys it has, wrapper abilities such as source-line groups).
Copy conventions exactly: field names, enum spellings, tag names, label strings, surface fields.
Do not invent enum values or fields you have not seen in the evidence; prefer adapting the
nearest fragment minimally.

Two kinds of value cannot be derived from the card and are compared loosely:
  * integer "id" fields (token card ids): copy the one from your evidence, any integer is accepted;
  * 32-number byte arrays (identity hashes such as "activation_definition", or "definition" inside
    a linked pair): keep the field wherever the analogous evidence fragment has it and fill it with
    any 32 numbers, using the SAME numbers in places that the evidence shows sharing one hash and
    different numbers otherwise. Do not drop these fields.
Tags ending in a source span like "_l32_s70_e98" are compared by which effects they link, not by the
digits: keep them consistent within the card.

Write one file per task: {pred}/<TASK id>.json containing ONLY the JSON object.

Three commands are available. Use them; do not guess when you can look.

  python3 {script} search --corpus {corpus} --out {out} --id <TASK id> --text "<rules wording>"
  python3 {script} search --corpus {corpus} --out {out} --id <TASK id> --contains '<IR substring>'
      More evidence on demand from the whole compiled corpus. --text finds abilities whose text is
      closest to the wording you give (search for the exact clause you are unsure about, e.g.
      "choose one", "activate only if", "can't be blocked unless"). --contains finds fragments whose
      IR contains a literal substring (e.g. '"kind":"ChooseModeEffect"' or 'ThisBlocks') so you can
      confirm an effect kind, enum value or field exists and see how it is used. If the per-line
      evidence does not show a construct the card needs, search before writing it. Never invent an
      effect kind, enum value or field name: find it first.

  python3 {script} vocab --corpus {corpus} --like "<words>"
      The IR's schema vocabulary: every effect kind and enum variant name that exists, with where
      it is used (e.g. --like "blocked unless", --like "must attack", --like "flashback"). All the
      words must occur in the name. The compiler has many dedicated, very specific variants
      (a static ability named after the exact rule it implements, for instance), so when a clause
      is unusual, look for a dedicated name BEFORE composing it from generic pieces. A name listed
      here exists even if `search --contains` finds no example of it; a dedicated static ability
      with no example is normally written {{"id":"<Name>","label":"<the clause, lowercase>","payload":"None"}}.

  python3 {script} check --corpus {corpus} --out {out} --id <TASK id>
      Loads the file you wrote in the game engine. It prints the rejection error, or the engine's
      rendering of your IR next to the card's rules text, plus any fields of yours the engine
      silently ignored (an ignored field means a wrong name or place). Check every task, and keep
      fixing and re-checking until it loads, nothing is ignored, and the rendering says exactly what
      the card says (up to 10 checks per task). The rendering is lossy: matching text is necessary,
      not sufficient, so still prefer verbatim evidence over a guess that happens to render.

--contains also matches top-level card fields ({{"top_level": ...}} fragments: alternative casts such
as Flashback, optional and additional costs, aura attachment), so use it for those too.

Source-line group wrappers: a rules line that lowers to static abilities is sometimes preceded in
"abilities" by a wrapper entry {{"kind":{{"Static":{{"id":"SourceLineStaticGroup","label":"source-line
static group","payload":{{"SourceLineStaticGroup":{{"member_count":N}}}}}}}}}} followed by its N members.
Across the corpus: a line with exactly two static members is wrapped about 97% of the time; a
card whose only static line has one member is never wrapped; comma-separated keyword lists
("Flying, deathtouch") are usually NOT wrapped; when a card has several static lines, single
non-keyword sentences are wrapped in roughly a quarter of cases. Decide from fragments and
whole-card examples with the same mix of lines (search --contains 'SourceLineStaticGroup' with a
similar --text if unsure), and keep per-line fragments' wrappers exactly as the evidence has them.

Conventions that hold across the corpus: designation strings are the name lowercased with
apostrophes removed ("heros shield"); an Aura card has a top-level "aura_attach_filter" matching
its Enchant line as well as the Enchant ability; spell filters ("a spell that ...") carry
"zone":"Stack" and usually "has_mana_cost":true like the other spell filters in your evidence.

Edit your answer files only with the Write/Edit tools. Run only these three commands, exactly as
shown, and read no file other than this one.

Finally write {out}/conf_{batch}.txt with one line per task "<id> <confidence 0-1>" and reply
with the same list.
"""


def prepare(args):
    corpus = Corpus(args.corpus)
    corpus.build_retrieval()
    os.makedirs(os.path.join(args.out, "pred"), exist_ok=True)
    names = [l.strip() for l in open(args.names) if l.strip()]
    tasks, truth = [], {}
    for idx, name in enumerate(names):
        ti = corpus.by_name.get(name.lower())
        if ti is None:
            continue
        card = corpus.cards[ti]
        banned = corpus.banned(ti)
        lines = rule_units(card["card_text"])
        evidence = []
        for line in lines:
            queries = [line]
            if len(line) < 60 and "," in line and ":" not in line and "." not in line:
                queries += [p.strip() for p in line.split(",") if p.strip()]
            hits, seen = [], set()
            for qi, q in enumerate(queries):
                for sim, fi in corpus.near_frags(q, banned, args.kline if qi == 0 else 1, card["name"]):
                    if fi not in seen:
                        seen.add(fi)
                        hits.append((sim, fi))
            evidence.append({"line": line, "hits": [
                {"similarity": sim, "text": corpus.frags[fi][1], "from": corpus.cards[corpus.frags[fi][0]]["name"],
                 "ir": corpus.frags[fi][2]} for sim, fi in hits]})
        whole = [{"similarity": s, "name": corpus.cards[i]["name"], "card": corpus.cards[i]["card_text"],
                  "ir": corpus.cards[i]["ir"]} for s, i in corpus.near_cards(ti, banned, args.kcard)]
        tid = f"c{idx:03d}"
        tasks.append({"id": tid, "name": card["name"], "card": card["card_text"], "evidence": evidence, "whole": whole,
                      "banned": sorted(corpus.cards[i]["name"] for i in banned)})
        truth[tid] = card["ir"]
    json.dump(tasks, open(os.path.join(args.out, "tasks.json"), "w"))
    os.makedirs(args.truth, exist_ok=True)
    json.dump(truth, open(os.path.join(args.truth, "truth.json"), "w"))
    script = os.path.abspath(__file__)
    for b in range(0, len(tasks), args.batch):
        bid = f"{b // args.batch:02d}"
        parts = [PROMPT.format(pred=os.path.join(args.out, "pred"), script=script, corpus=args.corpus,
                               out=args.out, batch=bid)]
        for t in tasks[b : b + args.batch]:
            parts.append(f"\n\n=================== TASK {t['id']} ===================\nCARD TO ENCODE:\n{t['card']}\n\nPER-LINE EVIDENCE:\n")
            for ev in t["evidence"]:
                parts.append(f"\n* line: {ev['line']}\n")
                for h in ev["hits"]:
                    parts.append(f"  - similarity {h['similarity']} | \"{h['text']}\" [{h['from']}]\n    {json.dumps(h['ir'], separators=(',', ':'))}\n")
            parts.append("\nWHOLE-CARD EXAMPLES:\n")
            for w in t["whole"]:
                parts.append(f"\n--- {w['name']} (similarity {w['similarity']}) ---\n{w['card']}\nIR:\n{json.dumps(w['ir'], separators=(',', ':'))}\n")
        open(os.path.join(args.out, f"batch_{bid}.md"), "w").write("".join(parts))
    print(f"{len(tasks)} tasks -> {args.out}", file=sys.stderr)


def inflate_pred(corpus, name, pred):
    card = corpus.cards[corpus.by_name[name.lower()]]
    body = E.inflate(pred, corpus.defaults, corpus.tri)
    body["card"] = card["header"]
    body["canonical_text"] = ""
    body["ability_labels"] = [""] * len(body.get("abilities") or [])
    return body


def check(args):
    corpus = Corpus(args.corpus)
    task = next(t for t in json.load(open(os.path.join(args.out, "tasks.json"))) if t["id"] == args.id)
    path = os.path.join(args.out, "pred", args.id + ".json")
    try:
        pred = json.load(open(path))
    except (OSError, ValueError) as e:
        print(f"REJECTED: cannot read prediction as JSON: {e}")
        return
    if not isinstance(pred, dict):
        print("REJECTED: the IR must be a JSON object")
        return
    res = E.load_batch([{"id": args.id, "ir": inflate_pred(corpus, task["name"], pred)}]).get(args.id, {"stage": "no-output"})
    if res["stage"] != "ok":
        error = res.get("error", "")
        head, _, detail = error.partition(" | payload errors: ")
        print(f"REJECTED at {res['stage']}: {head[:800]}")
        reasons = list(dict.fromkeys(detail.split(" ; "))) if detail else []
        if reasons:
            print("Effect payloads that do not decode (fix these; the kind exists unless it says unknown):")
            for r in reasons[:12]:
                print("  " + r[:400])
        return
    mine = collections.Counter(E.leaves(E.normalize(pred)))
    kept = collections.Counter(E.leaves(E.normalize(E.compact(res["ir"], corpus.tri))))
    ignored = [f"{path} = {value}" for (path, value), n in (mine - kept).items()]
    print("LOADED in the engine.")
    if ignored:
        print("\nFields of yours the engine ignored or changed (wrong name, place or value):")
        for line in ignored[:25]:
            print("  " + line[:200])
    print("\nEngine rendering of your IR:")
    print(res["audit"])
    print("\nCard rules text:")
    print("\n".join(card_lines(task["card"])))


def search(args):
    d = pickle.load(open(os.path.join(args.corpus, "frags.pkl"), "rb"))
    task = next(t for t in json.load(open(os.path.join(args.out, "tasks.json"))) if t["id"] == args.id)
    banned = set(task.get("banned", [])) | {task["name"]}
    frags, names = d["frags"], d["names"]
    hits = []
    if args.contains:
        for ci, text, body in frags:
            if args.contains in body and names[ci] not in banned:
                hits.append((len(body), text, names[ci], body))
        hits.sort()
        print(f"{len(hits)} fragments contain that substring; showing the {min(args.k, len(hits))} shortest")
    else:
        idf, q = d["idf"], line_feats(mask_name(args.text or "", task["name"]))
        qn = math.sqrt(sum(idf.get(x, 0) ** 2 for x in q)) or 1.0
        scored = []
        for i, fs in enumerate(d["feats"]):
            common = q & fs
            if common and names[frags[i][0]] not in banned:
                fn = math.sqrt(sum(idf[x] ** 2 for x in fs)) or 1.0
                scored.append((sum(idf[x] ** 2 for x in common) / (qn * fn), i))
        scored.sort(reverse=True)
        hits = [(round(sim, 3), frags[i][1], names[frags[i][0]], frags[i][2]) for sim, i in scored]
    seen, shown = set(), 0
    for key, text, name, body in hits:
        if body in seen:
            continue
        seen.add(body)
        shown += 1
        print(f"- {key} | \"{text}\" [{name}]\n  {body[:6000]}")
        if shown == args.k:
            break
    if not shown:
        print("no fragments found")


def score(args):
    corpus = Corpus(args.corpus)
    tasks = json.load(open(os.path.join(args.out, "tasks.json")))
    truth = json.load(open(os.path.join(args.truth, "truth.json")))
    conf = {}
    for f in glob.glob(os.path.join(args.out, "conf_*.txt")):
        for l in open(f):
            p = l.split()
            if len(p) >= 2:
                try:
                    conf[p[0]] = float(p[1])
                except ValueError:
                    pass
    rows, batch = [], []
    for t in tasks:
        gold = E.normalize(truth[t["id"]])
        # no-model baseline: stitch the top fragment of every line together
        base = {}
        for ev in t["evidence"]:
            if ev["hits"]:
                frag = ev["hits"][0]["ir"]
                if "abilities" in frag:
                    base.setdefault("abilities", []).extend(frag["abilities"])
                elif "top_level" not in frag:
                    base.update(frag)
        for w in t["whole"][:1]:
            for k, v in w["ir"].items():
                if k not in ("abilities", "spell_effect"):
                    base.setdefault(k, v)
        base = E.normalize(base)
        path = os.path.join(args.out, "pred", t["id"] + ".json")
        pred = None
        if os.path.exists(path):
            try:
                pred = json.load(open(path))
            except ValueError:
                pred = None
        row = {"id": t["id"], "name": t["name"], "has_pred": pred is not None,
               "exact": pred is not None and E.normalize(pred) == gold,
               "f1": E.f1(E.normalize(pred), gold) if pred is not None else 0.0,
               "base_exact": base == gold, "base_f1": E.f1(base, gold),
               "top_sim": min((ev["hits"][0]["similarity"] for ev in t["evidence"] if ev["hits"]), default=0.0),
               "conf": conf.get(t["id"])}
        rows.append(row)
        if isinstance(pred, dict):
            batch.append({"id": t["id"], "ir": inflate_pred(corpus, t["name"], pred)})
        batch.append({"id": t["id"] + ":gold", "ir": inflate_pred(corpus, t["name"], truth[t["id"]])})
    res = E.load_batch(batch) if not args.no_engine else {}
    for r in rows:
        p, g = res.get(r["id"], {}), res.get(r["id"] + ":gold", {})
        r["loads"] = p.get("stage") == "ok"
        r["gold_loads"] = g.get("stage") == "ok"
        r["raw_exact"] = r["exact"]
        if r["loads"] and r["gold_loads"]:
            # compare in the engine's own normal form: both sides inflated, loaded and re-encoded
            pn, gn = (E.normalize(E.compact(x["ir"], corpus.tri)) for x in (p, g))
            r["exact"], r["f1"] = pn == gn, E.f1(pn, gn)
        r["text_same"] = r["loads"] and r["gold_loads"] and p["audit"] == g["audit"]
        r["error"] = p.get("error", "")[:160]
    n = len(rows)
    done = [r for r in rows if r["has_pred"]]
    m = len(done) or 1
    print(f"tasks {n}, predictions {len(done)}, reference IR reloads after inflation {sum(r['gold_loads'] for r in rows)}/{n}")
    print(f"  raw JSON exact (before engine normal form): {sum(r['raw_exact'] for r in done)}/{len(done)}")
    print(f"  model: exact {sum(r['exact'] for r in done)}/{len(done)} ({sum(r['exact'] for r in done)/m:.1%}), "
          f"F1 {sum(r['f1'] for r in done)/m:.3f}, loads {sum(r['loads'] for r in done)}, same text {sum(r['text_same'] for r in done)}")
    print(f"  stitch-top-fragments baseline: exact {sum(r['base_exact'] for r in rows)}/{n} ({sum(r['base_exact'] for r in rows)/n:.1%}), "
          f"F1 {sum(r['base_f1'] for r in rows)/n:.3f}")
    for lo, hi in ((0, 0.6), (0.6, 0.9), (0.9, 1.01)):
        rs = [r for r in done if lo <= r["top_sim"] < hi]
        if rs:
            print(f"  weakest-line similarity {lo}-{min(hi, 1.0)}: n={len(rs)} exact {sum(r['exact'] for r in rs)/len(rs):.1%}")
    if args.verbose:
        for r in sorted(rows, key=lambda r: r["f1"]):
            if not r["exact"]:
                print(f"   {r['id']} f1 {r['f1']:.2f} base {r['base_f1']:.2f} sim {r['top_sim']:.2f} conf {r['conf']} "
                      f"{'L' if r['loads'] else '-'}{'T' if r['text_same'] else '-'} {r['name']}  {r['error'][:70]}")
    json.dump(rows, open(os.path.join(args.out, "scores.json"), "w"), indent=1)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("mode", choices=["index", "prepare", "check", "search", "vocab", "score"])
    ap.add_argument("--corpus", required=True)
    ap.add_argument("--out")
    ap.add_argument("--truth", help="directory for truth.json, kept apart from the model-visible --out")
    ap.add_argument("--names")
    ap.add_argument("--id")
    ap.add_argument("--text")
    ap.add_argument("--contains")
    ap.add_argument("--like")
    ap.add_argument("--k", type=int, default=5)
    ap.add_argument("--kline", type=int, default=3)
    ap.add_argument("--kcard", type=int, default=2)
    ap.add_argument("--batch", type=int, default=5)
    ap.add_argument("--verbose", action="store_true")
    ap.add_argument("--no-engine", action="store_true")
    ap.add_argument("--frags-only", action="store_true")
    a = ap.parse_args()
    {"index": index, "prepare": prepare, "check": check, "search": search, "vocab": vocab, "score": score}[a.mode](a)
