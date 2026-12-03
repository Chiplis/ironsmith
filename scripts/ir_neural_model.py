#!/usr/bin/env python3
"""Trainable local model: rules text -> card IR, a small encoder-decoder transformer.

The card is abstracted exactly as in ir_local_model.py (numbers, mana, colours, subtypes and the
card's own name become indexed slots), so the network only has to learn structure; slot values are
copied back in by `Abstractor.instantiate`. Trained from scratch on the compiler's own output.

Retrieval: every rules line also brings the closest line from another corpus card together with
the IR that line compiled to, so the network can copy precedent instead of recalling it.

  data    --corpus C --out D --test T/out/tasks.json [--dev U/out/tasks.json --dev-n 500]
  train   --data D [--epochs N --d 384 --layers 6]
  predict --data D --tasks T/out/tasks.json --out O      (writes O/pred/<id>.json, O/conf_neural.txt)
  check   --corpus C --out O      render each answer in the engine and compare with the card's own text
"""
import argparse
import collections
import difflib
import json
import math
import os
import pickle
import random
import re
import sys
import time
import zlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ir_local_model as M  # noqa: E402
import ir_loo_lines as L  # noqa: E402

MARK = "\u0001"
PH = re.compile(MARK + r"([A-Z])([\d,]+)([^" + MARK + r"\d,]*)" + MARK)
PIECE = re.compile(MARK + "[^" + MARK + "]*" + MARK + r"| ?(?:[A-Za-z]+|\d+|[^\sA-Za-z\d" + MARK + r"])|\s", re.S)
IN_TOK = re.compile(r"<[^>\s]+>|~name|~short|~|@\w+|\{[^}\s]*\}|[a-z]+|\d|[^\sa-z\d]")
SLOT_TOK = re.compile(r"<(?:n[\d-]*|m|mx|w|c|s|a|y|q)>|~name|~short|~")
PAD, BOS, EOS, UNK = 0, 1, 2, 3
DIM = 8192  # hashed features for line similarity
SPECIAL = ["<pad>", "<bos>", "<eos>", "<unk>"]


# --- linearisation -----------------------------------------------------------------------------
def string_pieces(s):
    """A free-text string as pieces that concatenate back to it exactly."""
    found = PIECE.findall(s)
    if "".join(found) != s:
        return None
    out = []
    for piece in found:
        if piece.startswith(MARK):
            ph = PH.fullmatch(piece)
            if not ph:
                return None
            out.append(("ph", ph.group(1)))
            out.extend(("i", i) for i in ph.group(2).split(","))
            out.append(("x", ph.group(3)))
        elif len(piece) == 1 and piece.isspace():
            out.append(("c", piece))
        else:
            out.append(("w", piece))
    return out


def linear(v, out):
    """IR tree -> symbolic tokens (kind, text). Dict keys sorted; commas and colons implied."""
    if isinstance(v, dict):
        out.append(("{", ""))
        for k in sorted(v):
            out.append(("k", k))
            linear(v[k], out)
        out.append(("}", ""))
    elif isinstance(v, list):
        out.append(("[", ""))
        for x in v:
            linear(x, out)
        out.append(("]", ""))
    elif isinstance(v, bool) or v is None:
        out.append(("a", json.dumps(v)))
    elif isinstance(v, int):
        out.append(("n", str(v)))
    elif isinstance(v, str):
        if v and " " not in v and MARK not in v:
            out.append(("s", v))
        else:
            pieces = string_pieces(v)
            if pieces is None:
                raise ValueError("unsplittable string")
            out.append(("q", ""))
            out.extend(pieces)
            out.append(("/q", ""))
    else:
        raise ValueError(f"unexpected {type(v)}")
    return out


def spell(tok):
    """A symbol missing from the vocabulary, written out character by character."""
    kind, text = tok
    if kind == "w":
        return [("c", ch) for ch in text]
    if kind == "s":
        return [("q", "")] + [("c", ch) for ch in text] + [("/q", "")]
    if kind == "n":
        return [("nq", "")] + [("c", ch) for ch in text] + [("/nq", "")]
    return None


def parse(tokens):
    """Symbolic tokens -> IR tree; raises ValueError on anything malformed."""
    pos = [0]

    def peek():
        if pos[0] >= len(tokens):
            raise ValueError("truncated")
        return tokens[pos[0]]

    def take():
        t = peek()
        pos[0] += 1
        return t

    def text_until(end):
        parts = []
        while True:
            kind, text = take()
            if kind == end:
                return "".join(parts)
            if kind in ("w", "c"):
                parts.append(text)
            elif kind == "ph":
                idx = []
                while peek()[0] == "i":
                    idx.append(take()[1])
                sfx = take()
                if sfx[0] != "x" or not idx:
                    raise ValueError("bad placeholder")
                parts.append(MARK + text + ",".join(idx) + sfx[1] + MARK)
            else:
                raise ValueError(f"{kind} inside string")

    def value():
        kind, text = take()
        if kind == "{":
            d = {}
            while peek()[0] != "}":
                k = take()
                if k[0] != "k" or k[1] in d:
                    raise ValueError("bad key")
                d[k[1]] = value()
            take()
            return d
        if kind == "[":
            a = []
            while peek()[0] != "]":
                a.append(value())
            take()
            return a
        if kind == "a":
            return json.loads(text)
        if kind == "n":
            return int(text)
        if kind == "s":
            return text
        if kind == "q":
            return text_until("/q")
        if kind == "nq":
            return int(text_until("/nq"))
        raise ValueError(f"unexpected {kind}")

    v = value()
    if pos[0] != len(tokens):
        raise ValueError("trailing tokens")
    return v


def dict_name(vc, enclosing_kind):
    """What kind of object a dict is, as far as its position tells: the key it sits under, or
    for an effect's payload the effect kind."""
    key = vc[1].replace("[]", "")
    return "payload@" + enclosing_kind if key == "payload" and enclosing_kind else key


def learn_schema(trees):
    """The shape of the IR as the compiler (and engine-accepted mutations) actually produce it:
    which keys an object may and must have, and which values each field takes. Learned from
    data rather than from the Rust types, so it describes the token-level form the model emits."""
    keys = {}
    vals = collections.defaultdict(set)

    def walk(v, vc, enclosing_kind):
        if isinstance(v, dict):
            vals[vc].add("{")
            ctx = (vc[0], dict_name(vc, enclosing_kind))
            k = keys.setdefault(ctx, {"n": 0, "count": collections.Counter()})
            k["n"] += 1
            k["count"].update(v.keys())
            kind = v.get("kind") if isinstance(v.get("kind"), str) else None
            for key, x in v.items():
                walk(x, (ctx[1], key), kind)
        elif isinstance(v, list):
            vals[vc].add("[")
            for x in v:
                walk(x, (vc[0], vc[1] + "[]"), enclosing_kind)
        elif isinstance(v, bool) or v is None:
            vals[vc].add(("a", json.dumps(v)))
        elif isinstance(v, int):
            vals[vc].add(("n", str(v)))
        elif v and " " not in v and MARK not in v:
            vals[vc].add(("s", v))
        else:
            vals[vc].add("q")

    for t in trees:
        walk(t, ("", ""), None)
    out_keys = {ctx: (frozenset(k["count"]), frozenset(x for x, c in k["count"].items() if c == k["n"]) if k["n"] >= 5 else frozenset())
                for ctx, k in keys.items()}
    out_vals = {}
    for vc, seen in vals.items():
        strings = {x for x in seen if isinstance(x, tuple) and x[0] == "s"}
        numbers = {x for x in seen if isinstance(x, tuple) and x[0] == "n"}
        out_vals[vc] = {"shapes": {x for x in seen if isinstance(x, str)}, "atoms": {x for x in seen if isinstance(x, tuple)},
                        "any_string": len(strings) > 40, "has_string": bool(strings) or "q" in seen,
                        "any_number": len(numbers) > 15, "has_number": bool(numbers)}
    # an unseen card uses fields in positions the training cards did not: fall back to what the
    # same kind of object, or the same field, takes anywhere
    name_keys = collections.defaultdict(set)
    for (_, name), (allowed, _) in out_keys.items():
        name_keys[name] |= allowed
        if name.startswith("payload@"):
            name_keys["payload"] |= allowed  # an effect whose kind had to be spelled out
    # the same type sits under many names (a filter under "filter", "Block", "MatchingFilter"):
    # names whose key sets overlap substantially are taken to be one type and share their keys
    names, group = list(name_keys), {}

    def find(x):
        while group.get(x, x) != x:
            x = group[x]
        return x

    by_key = collections.defaultdict(list)
    for n in names:
        if n != "payload":
            for k in name_keys[n]:
                by_key[k].append(n)
    shared = collections.Counter()
    for k, ns in by_key.items():
        if len(ns) <= 400:
            for i, a in enumerate(ns):
                for b in ns[i + 1:]:
                    shared[(a, b)] += 1
    for (a, b), c in shared.items():
        if c >= 3 and c >= 0.25 * len(name_keys[a] | name_keys[b]):
            group[find(a)] = find(b)
    merged = collections.defaultdict(set)
    for n in names:
        merged[find(n)] |= name_keys[n]
    name_keys = {n: (merged[find(n)] if n != "payload" else name_keys[n]) for n in names}
    key_vals = {}
    for (_, key), rule in out_vals.items():
        merged = key_vals.setdefault(key, {"shapes": set(), "atoms": set(), "any_string": False, "has_string": False,
                                           "any_number": False, "has_number": False})
        for f in ("shapes", "atoms"):
            merged[f] |= rule[f]
        for f in ("any_string", "has_string", "any_number", "has_number"):
            merged[f] = merged[f] or rule[f]
    return {"keys": out_keys, "vals": out_vals, "name_keys": dict(name_keys), "key_vals": key_vals}


def schema_allows(schema, vc, what, sym=None):
    """Is this shape ("{", "[", "q", "nq") or atom permitted as the value at `vc`?"""
    for rule in (schema["vals"].get(vc), schema["key_vals"].get(vc[1])):
        if rule is None:
            continue
        if what == "atom":
            if sym in rule["atoms"] or (sym[0] == "s" and rule["any_string"]) or (sym[0] == "n" and rule["any_number"]):
                return True
        elif what == "q":
            if rule["has_string"]:
                return True
        elif what == "nq":
            if rule["has_number"]:
                return True
        elif what in rule["shapes"]:
            return True
    return False


def value_done(stack):
    """Parser state after a complete value under `stack`."""
    if not stack:
        return stack, True
    top = stack[-1]
    return (stack[:-1] + (("d", "k", top[2], top[3], top[4], top[5], None),), False) if top[0] == "d" else (stack, False)


def advance(state, sym, schema=None):
    """Grammar of the linearised IR: state after `sym`, or None if it cannot come next.
    A state is (stack of open frames, finished). With a schema, keys and values must also be
    ones the IR permits where they stand.
    Frames: ("d", need, keys seen, name, parent name, kind, current key), ("l", value context),
    ("q",), ("nq", digits), ("ph", indices)."""
    stack, finished = state
    kind, text = sym
    if finished:
        return None
    top = stack[-1] if stack else None
    if top and top[0] == "ph":  # placeholder: one or more slot numbers, then its suffix
        if kind == "i":
            return stack[:-1] + (("ph", top[1] + 1),), False
        return (stack[:-1], False) if kind == "x" and top[1] else None
    if top and top[0] == "q":
        if kind in ("w", "c"):
            return state
        if kind == "ph":
            return stack + (("ph", 0),), False
        return value_done(stack[:-1]) if kind == "/q" else None
    if top and top[0] == "nq":
        if kind == "c" and (text.isdigit() or (text == "-" and not top[1])):
            return stack[:-1] + (("nq", top[1] + 1),), False
        return value_done(stack[:-1]) if kind == "/nq" and top[1] else None
    if top and top[0] == "d" and top[1] == "k":
        allowed = schema["keys"].get((top[4], top[3])) if schema else None
        if kind == "k" and text not in top[2]:
            if schema and text not in schema["name_keys"].get(top[3], ()):
                return None
            return stack[:-1] + (("d", "v", top[2] | {text}, top[3], top[4], top[5], text),), False
        if kind == "}":
            if schema and allowed is not None and not allowed[1] <= top[2]:
                return None  # a field this object always has is missing
            return value_done(stack[:-1])
        return None
    if top and top[0] == "l" and kind == "]":
        return value_done(stack[:-1])
    # a value starts here
    vc = ("", "") if top is None else (top[3], top[6]) if top[0] == "d" else top[1]
    if kind == "{":
        name = dict_name(vc, top[5] if top and top[0] == "d" else None)
        if schema and (not schema_allows(schema, vc, "{") or name not in schema["name_keys"]):
            return None
        return stack + (("d", "k", frozenset(), name, vc[0], None, None),), False
    if kind == "[":
        if schema and not schema_allows(schema, vc, "["):
            return None
        return stack + (("l", (vc[0], vc[1] + "[]")),), False
    if kind in ("a", "n", "s"):
        if schema and not schema_allows(schema, vc, "atom", sym):
            return None
        if kind == "s" and top and top[0] == "d" and top[6] == "kind":
            stack = stack[:-1] + (("d", top[1], top[2], top[3], top[4], text, top[6]),)
        return value_done(stack)
    if kind == "q":
        return (stack + (("q",),), False) if not schema or schema_allows(schema, vc, "q") else None
    if kind == "nq":
        return (stack + (("nq", 0),), False) if not schema or schema_allows(schema, vc, "nq") else None
    return None


def advance_token(state, symbols, schema=None):
    """A vocabulary token may stand for a run of symbols; all of them must fit."""
    for sym in symbols:
        state = advance(state, sym, schema)
        if state is None:
            return None
    return state


def load_schema(data_dir, d):
    """Schema learned from every training target, cached next to the data."""
    path = os.path.join(data_dir, "schema.pkl")
    if os.path.exists(path):
        return pickle.load(open(path, "rb"))
    itos, expand = d["out_vocab"], d["expand"]
    trees, seen = [], set()
    for row in d["train"]:
        key = tuple(row[2])
        if key in seen:
            continue
        seen.add(key)
        trees.append(parse([tuple(itos[b]) for i in row[2][1:-1] for b in expand.get(i, [i])]))
    schema = learn_schema(trees)
    pickle.dump(schema, open(path, "wb"))
    return schema


class Vocab:
    def __init__(self, counts, min_count):
        self.itos = list(SPECIAL) + sorted(t for t, c in counts.items() if c >= min_count)
        self.stoi = {t: i for i, t in enumerate(self.itos)}

    def __len__(self):
        return len(self.itos)


def out_ids(symbols, vocab):
    ids = []
    for tok in symbols:
        if tok in vocab.stoi:
            ids.append(vocab.stoi[tok])
            continue
        spelled = spell(tok)
        if spelled is None or any(t not in vocab.stoi for t in spelled):
            return None
        ids.extend(vocab.stoi[t] for t in spelled)
    return ids


def learn_merges(seqs, n_base, rounds, per_round, min_count):
    """Byte-pair style merging over output tokens: the IR repeats long runs of boilerplate, and
    one token per run makes sequences several times shorter.
    -> (merged seqs, expand table, the rounds to replay on new data)."""
    expand, log = {}, []
    for _ in range(rounds):
        pairs = collections.Counter()
        for q in seqs:
            pairs.update(zip(q, q[1:]))
        chosen, used = {}, set()
        for (a, b), c in pairs.most_common(per_round * 4):
            if c < min_count or len(chosen) >= per_round:
                break
            if a in used or b in used or a == b or a < len(SPECIAL) or b < len(SPECIAL):
                continue
            used |= {a, b}
            new = n_base + len(expand)
            chosen[(a, b)] = new
            expand[new] = expand.get(a, [a]) + expand.get(b, [b])
        if not chosen:
            break
        log.append(chosen)
        seqs = [apply_merges(q, [chosen]) for q in seqs]
    return seqs, expand, log


def apply_merges(q, rounds):
    for chosen in rounds:
        out, i, n = [], 0, len(q)
        while i < n:
            new = chosen.get((q[i], q[i + 1])) if i + 1 < n else None
            if new is None:
                out.append(q[i])
                i += 1
            else:
                out.append(new)
                i += 2
        q = out
    return q


# --- examples ----------------------------------------------------------------------------------
def first_index(v):
    """A placeholder lists every slot holding its value; keep the first. The input says which
    slots hold equal values, so this is what the network can actually know."""
    if isinstance(v, dict):
        return {k: first_index(x) for k, x in v.items()}
    if isinstance(v, list):
        return [first_index(x) for x in v]
    if isinstance(v, str) and MARK in v:
        return PH.sub(lambda m: MARK + m.group(1) + str(min(map(int, m.group(2).split(",")))) + m.group(3) + MARK, v)
    return v


def numbered(key, slots, offset, classes=None):
    """Key tokens with each slot marker followed by its card-wide number (and `= #k` when an
    earlier slot k holds the same value)."""
    body, out, n = IN_TOK.findall(key), [], 0
    indexed = sum(1 for t in body if SLOT_TOK.fullmatch(t)) == len(slots)
    for t in body:
        out.append(t)
        if indexed and SLOT_TOK.fullmatch(t):
            out.append(f"#{offset + n}")
            if classes is not None and classes[offset + n] != offset + n:
                out += ["=", f"#{classes[offset + n]}"]
            n += 1
    return out


def card_input(ab, name, card_text, task="ir"):
    """-> {toks, slots, lines: [(key, slots, offset)], joined} or None."""
    units = M.card_units(card_text)
    if not units:
        return None
    kind = M.card_kind(card_text)
    keys = [M.unit_key(ab, u, name, kind) for u in units]
    slots = [s for _, sl in keys for s in sl]
    first, classes = {}, []
    for i, (k, value, _) in enumerate(slots):
        classes.append(first.setdefault((k, json.dumps(value)), i))
    type_line = next((l[5:].strip().lower() for l in card_text.split("\n") if l.startswith("Type:")), "")
    # the task comes first: "ir" asks for the card's IR, "text" for the same card in wording the parser accepts
    toks, lines, offset = ["task", task, "type"] + IN_TOK.findall(type_line), [], 0
    for key, sl in keys:
        toks += ["|"] + numbered(key, sl, offset, classes)
        lines.append((key, sl, offset))
        offset += len(sl)
    joined = None
    if len(units) > 1:  # a spell body is often recorded as one piece
        joined = M.unit_key(ab, (" ".join(u[0] for u in units), any(u[1] for u in units)), name, kind)
    return {"toks": toks, "slots": slots, "lines": lines, "joined": joined, "units": units,
            "group": json.dumps([[k for k, _ in keys], [s[1] for s in slots]])}


def attempt_tokens(rendering, name):
    """A previous attempt, as the engine renders it: the model sees what its answer came out as."""
    text = L.mask_name(" / ".join(l for l in rendering.split("\n") if l.strip() and not M.META.match(l)), name)
    return ["<attempt>"] + IN_TOK.findall(text.lower())[:150]


def attempt_block(ab, info, name, attempt_ir, result, encode):
    """A previous answer and what the engine made of it, for the fix task: the attempt's IR as
    output tokens, then either its rendering or the engine's error message."""
    out = ["<attempt>"]
    if attempt_ir is not None:
        try:
            ids = encode(linear(first_index(ab.abstract_ir(M.canonical(attempt_ir), info["slots"], name)), []))
        except (ValueError, TypeError, KeyError):
            ids = None
        if ids is not None and len(ids) <= 220:
            out += ids
    text = result or ""
    if text.startswith("error:"):
        return out + ["<result>", "error"] + IN_TOK.findall(text[6:].lower())[:60]
    body = L.mask_name(" / ".join(l for l in text.split("\n") if l.strip() and not M.META.match(l)), name)
    return out + ["<result>"] + IN_TOK.findall(body.lower())[:150]


def fix_data(args):
    """Training set for the fix task from the model's own mistakes: {name, card, ir, attempt_ir,
    result, held}. Uses the vocabulary of an existing data file so a trained adapter can go on."""
    d = pickle.load(open(os.path.join(args.data, "data.pkl"), "rb"))
    out_vocab = Vocab({}, 1)
    out_vocab.itos = [tuple(x) if isinstance(x, (list, tuple)) else x for x in d["out_vocab"]]
    out_vocab.stoi = {x: i for i, x in enumerate(out_vocab.itos)}
    in_stoi = {t: i for i, t in enumerate(d["in_vocab"])}

    def encode(symbols):
        ids = out_ids(symbols, out_vocab)
        return None if ids is None else apply_merges(ids, d["merge_rounds"])

    t = pickle.load(open(os.path.join(args.corpus, "templates.pkl"), "rb"))
    ab = M.Abstractor(t["subtypes"], t["pips"], t.get("counters", ()))
    ret = Retriever(d["entries"])
    rows = [json.loads(l) for l in open(args.fix)]
    infos = []
    for r in rows:
        info = card_input(ab, r["name"], r["card"], "fix")
        if info is not None:
            if r.get("held"):
                info["group"] = None
            infos.append((r, info))
    near = ret.nearest(sorted({l[0] for _, info in infos for l in info["lines"]}))
    made, why = [], collections.Counter()
    for r, info in infos:
        ir = M.canonical(r["ir"])
        try:
            abs_ir = first_index(ab.abstract_ir(ir, info["slots"], r["name"]))
            if ab.instantiate(abs_ir, info["slots"]) != ir:
                why["target not invertible"] += 1
                continue
            ids = encode(linear(abs_ir, []))
        except ValueError:
            ids = None
        if ids is None or len(ids) + 2 > d["max_len"]:
            why["target unusable"] += 1
            continue
        src = (info["toks"] + attempt_block(ab, info, r["name"], r.get("attempt_ir"), r.get("result"), encode)
               + ret.context(info, near, encode))[:d["max_in"]]
        made.append((r["name"], src_ids(src, in_stoi, d["n_out"]), [BOS] + ids + [EOS], src))
        why["fix examples"] += 1
    rng = random.Random(0)
    old = list(d["train"])
    rng.shuffle(old)
    d["train"] = old[:args.keep] + made * args.repeat
    os.makedirs(args.out, exist_ok=True)
    pickle.dump(d, open(os.path.join(args.out, "data.pkl"), "wb"))
    print(", ".join(f"{k} {v}" for k, v in why.items()) + f"; training rows {len(d['train'])} (kept {min(args.keep, len(old))} earlier rows)")


def features(key):
    toks = IN_TOK.findall(key)
    return {zlib.crc32(f.encode()) % DIM for f in toks + [a + " " + b for a, b in zip(toks, toks[1:])]}


class Retriever:
    """Rules-line pattern -> the IR fragment other cards compiled it to."""

    def __init__(self, entries):
        self.entries = entries  # key -> [(card group, abstract fragment JSON, slots in the line)]
        self.keys = sorted(entries)
        self.major, self.matrix, self.symbols = {}, None, {}
        df = collections.Counter(f for k in self.keys for f in features(k))
        self.idf = {f: math.log(len(self.keys) / c) for f, c in df.items()}

    def vectors(self, keys):
        import torch
        m = torch.zeros(len(keys), DIM)
        for i, k in enumerate(keys):
            for f in features(k):
                m[i, f] = self.idf.get(f, 0.0)
        return torch.nn.functional.normalize(m, dim=1)

    def nearest(self, queries, k=8):
        """-> {query: [keys by falling similarity]}"""
        import torch
        if self.matrix is None:
            self.matrix = self.vectors(self.keys)
        out = {}
        for at in range(0, len(queries), 512):
            chunk = queries[at:at + 512]
            top = (self.vectors(chunk) @ self.matrix.T).topk(min(k, len(self.keys)), dim=1).indices.tolist()
            for q, row in zip(chunk, top):
                out[q] = [self.keys[i] for i in row]
        return out

    def fragment(self, key, groups):
        """Most common fragment for `key` among cards outside `group` -> (symbols, slots) or None."""
        rows = self.entries.get(key)
        if not rows:
            return None
        if len(rows) > 200:  # one card cannot move a majority this large
            if key not in self.major:
                self.major[key] = collections.Counter(r[1] for r in rows).most_common(1)[0][0]
            best = self.major[key]
        else:
            tally = collections.Counter(r[1] for r in rows if r[0] not in groups)
            if not tally:
                return None
            best = tally.most_common(1)[0][0]
        if best not in self.symbols:
            self.symbols[best] = linear(json.loads(best), [])
        return self.symbols[best]

    def context(self, info, near, encode):
        """Input tokens after the card text: per line, the precedent and its IR (as output ids)."""
        out, group = [], info.get("groups", {info["group"]})
        queries = [(i, key, sl, off, True) for i, (key, sl, off) in enumerate(info["lines"])]
        if info["joined"]:
            queries.insert(0, ("all", info["joined"][0], info["joined"][1], 0, False))
        for i, key, sl, off, fallback in queries:
            symbols, shown = self.fragment(key, group), None
            if symbols is None and fallback:
                for other in near.get(key, []):
                    if other != key:
                        symbols = self.fragment(other, group)
                        if symbols is not None:
                            shown = other
                            break
            if symbols is None:
                continue
            ids = encode([(k, str(int(x) + off)) if k == "i" else (k, x) for k, x in symbols])
            if ids is None or len(ids) > 160:
                continue
            head = ["<ex>", f"@u{i}", "<same>"] if shown is None else \
                ["<ex>", f"@u{i}", "<near>"] + numbered(shown, [None] * len(SLOT_TOK.findall(" ".join(IN_TOK.findall(shown)))), off)
            out += head + ["<ir>"] + ids
        return out


def splits(args):
    """-> (names never trained on or retrieved from, monitoring names)."""
    test = json.load(open(args.test))
    held = {n.lower() for task in test for n in [task["name"]] + task.get("banned", [])}
    dev_names = set()
    if args.dev:
        dev = json.load(open(args.dev))
        random.Random(0).shuffle(dev)
        for task in dev:
            if len(dev_names) >= args.dev_n:
                break
            if task["name"].lower() not in held:
                dev_names.add(task["name"].lower())
                held |= {n.lower() for n in task.get("banned", [])}
    return held, dev_names


def make_data(args):
    corpus = L.Corpus(args.corpus)
    for card in corpus.cards:
        card["ir"] = M.canonical(card["ir"])
    t = pickle.load(open(os.path.join(args.corpus, "templates.pkl"), "rb"))
    ab = M.Abstractor(t["subtypes"], t["pips"], t.get("counters", ()))
    plain = json.loads(collections.Counter(
        json.dumps({k: v for k, v in c["ir"].items() if k not in ("abilities", "spell_effect")}, sort_keys=True)
        for c in corpus.cards).most_common(1)[0][0])
    held, dev_names = splits(args)
    rows, skipped, entries, group_of = [], collections.Counter(), collections.defaultdict(list), {}
    for card in corpus.cards:
        low, name = card["name"].lower(), card["name"]
        if low in held and low not in dev_names:
            continue
        info = card_input(ab, name, card["card_text"])
        if info is None:
            skipped["no units"] += 1
            continue
        # what each line compiled to, for other cards to look up
        frags = M.attribute(card, info["units"], plain)
        if frags == "joined":
            lines, frags = [info["joined"] or info["lines"][0][:2]], [{"spell_effect": card["ir"]["spell_effect"]}]
        else:
            lines = [l[:2] for l in info["lines"]]
        for (key, sl), f in zip(lines, frags or []):
            if not f:
                continue
            try:
                frag = first_index(ab.abstract_ir(f, sl, name))
                linear(frag, [])
            except ValueError:
                continue
            entries[key].append((info["group"], json.dumps(frag, sort_keys=True)))
        abs_ir = first_index(ab.abstract_ir(card["ir"], info["slots"], name))
        if ab.instantiate(abs_ir, info["slots"]) != card["ir"]:
            skipped["abstraction not invertible"] += 1
            continue
        try:
            symbols = linear(abs_ir, [])
        except ValueError:
            skipped["unsplittable string"] += 1
            continue
        assert parse(symbols) == abs_ir
        rows.append(("dev" if low in dev_names else "train", name, info, symbols))
        group_of[low] = info["group"]
    # recombined cards compiled by the real compiler: more examples of how lines compose
    rng, synthetic = random.Random(0), 0
    for line in open(args.synth) if args.synth else []:
        card = json.loads(line)
        if any(n.lower() in held or n.lower() in dev_names for n in card["sources"]):
            continue
        ir = M.canonical(card["ir"])
        info = card_input(ab, card["name"], card["card_text"])
        if info is None:
            continue
        abs_ir = first_index(ab.abstract_ir(ir, info["slots"], card["name"]))
        try:
            if ab.instantiate(abs_ir, info["slots"]) != ir:
                continue
            symbols = linear(abs_ir, [])
        except ValueError:
            continue
        # half the time hide the source cards, so a line's precedent is not always exact
        info["groups"] = {group_of.get(n.lower()) for n in card["sources"]} if rng.random() < 0.5 else set()
        rows.append(("train", card["name"], info, symbols))
        synthetic += 1
    # reworded cards: the same card as another author might phrase it. Each gives two examples,
    # its IR and its original (parser-accepted) wording.
    reworded = rewrites = 0
    for line in open(args.para) if args.para else []:
        card = json.loads(line)
        if card["source"].lower() in held or card["source"].lower() in dev_names:
            continue
        ir = M.canonical(card["ir"])
        info = card_input(ab, card["name"], card["card_text"])
        if info is None:
            continue
        info["groups"] = {group_of.get(card["source"].lower())}  # never show the card its own original
        try:
            abs_ir = first_index(ab.abstract_ir(ir, info["slots"], card["name"]))
            if ab.instantiate(abs_ir, info["slots"]) == ir:
                rows.extend([("train", card["name"], info, linear(abs_ir, []))] * args.para_repeat)
                reworded += 1
            target = {"rewrite": [l for l in card["orig_text"].split("\n") if not M.META.match(l) and l.strip()]}
            abs_text = first_index(ab.abstract_ir(target, info["slots"], card["name"]))
            if ab.instantiate(abs_text, info["slots"]) == target:
                as_text = dict(info, toks=["task", "text"] + info["toks"][2:])
                rows.extend([("train", card["name"], as_text, linear(abs_text, []))] * args.para_repeat)
                rewrites += 1
        except ValueError:
            continue
    # real cards are already in accepted wording: the rewrite of a real card is itself
    for split, name, info, _ in [r for r in rows if "groups" not in r[2] and r[0] == "train"][::5] if args.para else []:
        card = corpus.cards[corpus.by_name[name.lower()]]
        target = {"rewrite": [l for l in card["card_text"].split("\n") if not M.META.match(l) and l.strip()]}
        try:
            abs_text = first_index(ab.abstract_ir(target, info["slots"], name))
            if ab.instantiate(abs_text, info["slots"]) == target:
                rows.append(("train", name, dict(info, toks=["task", "text"] + info["toks"][2:]), linear(abs_text, [])))
                rewrites += 1
        except ValueError:
            continue
    # engine feedback: a real card together with the rendering of a near-miss IR -> the right IR
    fixes = 0
    real = {r[1]: r for r in rows if r[0] == "train" and "groups" not in r[2] and r[2]["toks"][1] == "ir"}
    for line in open(args.fix) if args.fix else []:
        card = json.loads(line)
        if card["name"] in real:
            _, name, info, symbols = real[card["name"]]
            body = "\n".join(l for l in card["card_text"].split("\n") if not M.META.match(l))
            rows.append(("train", name, dict(info, toks=["task", "fix"] + info["toks"][2:] + attempt_tokens(body, name)), symbols))
            fixes += 1
    train = [r for r in rows if r[0] == "train"]
    counts = collections.Counter(tok for r in train for tok in r[3])
    for r in train:  # characters are always available for spelling rare symbols
        for tok in r[3]:
            for sp in spell(tok) or []:
                counts[sp] += 2
    out_vocab = Vocab(counts, 2)
    based = []
    for split, name, info, symbols in rows:
        ids = out_ids(symbols, out_vocab)
        if ids is None:
            skipped["unspellable"] += 1
            continue
        based.append((split, name, info, ids))
    _, expand, merge_rounds = learn_merges([r[3] for r in based if r[0] == "train"], len(out_vocab),
                                           args.merge_rounds, args.merges_per_round, args.merge_min)

    def encode(symbols):
        ids = out_ids(symbols, out_vocab)
        return None if ids is None else apply_merges(ids, merge_rounds)

    ret = Retriever(dict(entries))
    near = ret.nearest(sorted({l[0] for r in based for l in r[2]["lines"]}))
    mixed, with_context = [], 0
    for split, name, info, ids in based:
        ids = apply_merges(ids, merge_rounds)
        if len(ids) + 2 > args.max_len:
            skipped["too long"] += 1
            continue
        ctx = ret.context(info, near, encode)
        with_context += bool(ctx)
        mixed.append((split, name, (info["toks"] + ctx)[:args.max_in], [BOS] + ids + [EOS]))
    in_vocab = Vocab(collections.Counter(x for r in mixed if r[0] == "train" for x in r[2] if isinstance(x, str)), 2)
    n_out = len(out_vocab) + len(expand)
    data = {"train": [], "dev": []}
    for split, name, src, tgt in mixed:
        data[split].append((name, src_ids(src, in_vocab.stoi, n_out), tgt, src))
    os.makedirs(args.out, exist_ok=True)
    pickle.dump({"in_vocab": in_vocab.itos, "out_vocab": out_vocab.itos, "expand": expand, "merge_rounds": merge_rounds,
                 "n_out": n_out, "max_len": args.max_len, "max_in": args.max_in, "entries": dict(entries), **data},
                open(os.path.join(args.out, "data.pkl"), "wb"))
    lens, ins = sorted(len(x[2]) for x in data["train"]), sorted(len(x[1]) for x in data["train"])
    print(f"train {len(data['train'])}, dev {len(data['dev'])}, held out {len(held)}; "
          f"in vocab {len(in_vocab)}, out vocab {len(out_vocab)} + {len(expand)} merges; "
          f"target length p50 {lens[len(lens) // 2]}, p99 {lens[int(len(lens) * .99)]}, max {lens[-1]}; "
          f"input length p50 {ins[len(ins) // 2]}, p99 {ins[int(len(ins) * .99)]}, max {ins[-1]}; "
          f"line patterns with precedent {len(entries)}; cards given precedent {with_context}/{len(mixed)}; "
          f"synthetic {synthetic}; reworded {reworded}; rewrite examples {rewrites}; fix examples {fixes}; "
          f"skipped {dict(skipped)}")


def src_ids(src, in_stoi, n_out):
    """Text tokens live after the output vocabulary in one shared embedding table."""
    return [x if isinstance(x, int) else n_out + in_stoi.get(x, UNK) for x in src]


# --- model -------------------------------------------------------------------------------------
def build_model(cfg):
    import torch
    import torch.nn as nn

    class Seq2Seq(nn.Module):
        def __init__(self):
            super().__init__()
            d = cfg["d"]
            self.emb = nn.Embedding(cfg["n_out"] + cfg["n_in"], d, padding_idx=PAD)
            self.n_out = cfg["n_out"]
            self.src_pos = nn.Embedding(cfg["max_in"], d)
            self.tgt_pos = nn.Embedding(cfg["max_len"], d)
            self.core = nn.Transformer(d_model=d, nhead=cfg["heads"], num_encoder_layers=cfg["enc_layers"],
                                       num_decoder_layers=cfg["layers"], dim_feedforward=4 * d,
                                       dropout=cfg["dropout"], batch_first=True, norm_first=True)
            self.scale = math.sqrt(d)
            for emb in (self.emb, self.src_pos, self.tgt_pos):
                nn.init.normal_(emb.weight, std=d ** -0.5)

        def encode(self, src):
            pos = torch.arange(src.size(1), device=src.device)
            return self.core.encoder(self.emb(src) * self.scale + self.src_pos(pos),
                                     src_key_padding_mask=src == PAD)

        def decode(self, memory, src, tgt):
            n = tgt.size(1)
            pos = torch.arange(n, device=tgt.device)
            causal = torch.triu(torch.ones(n, n, dtype=torch.bool, device=tgt.device), 1)
            h = self.core.decoder(self.emb(tgt) * self.scale + self.tgt_pos(pos), memory, tgt_mask=causal,
                                  tgt_key_padding_mask=tgt == PAD, memory_key_padding_mask=src == PAD)
            return h @ self.emb.weight[:self.n_out].T

        def forward(self, src, tgt):
            return self.decode(self.encode(src), src, tgt)

        def step(self, memory, src, tok, t, cache):
            """One decoding position with cached layer inputs. Buffers have a fixed length (the
            Mac GPU backend compiles a graph per shape); unused positions are masked."""
            layers = self.core.decoder.layers
            if cache is None:
                cache = torch.zeros(len(layers), tok.size(0), cfg["max_len"], cfg["d"], device=tok.device)
            unused = torch.arange(cfg["max_len"], device=tok.device)[None, :].expand(tok.size(0), -1) > t
            x = self.emb(tok)[:, None] * self.scale + self.tgt_pos.weight[t][None, None]
            for i, layer in enumerate(layers):
                cache[i, :, t] = layer.norm1(x)[:, 0]
                x = x + layer.self_attn(cache[i, :, t:t + 1], cache[i], cache[i], key_padding_mask=unused,
                                        need_weights=False)[0]
                x = x + layer.multihead_attn(layer.norm2(x), memory, memory, key_padding_mask=src == PAD,
                                             need_weights=False)[0]
                x = x + layer.linear2(layer.activation(layer.linear1(layer.norm3(x))))
            return self.core.decoder.norm(x)[:, 0] @ self.emb.weight[:self.n_out].T, cache

    return Seq2Seq()


def device():
    import torch
    return torch.device("mps" if torch.backends.mps.is_available() else "cuda" if torch.cuda.is_available() else "cpu")


def up(n, step):
    return -(-n // step) * step


def batches(rows, budget, shuffle, seed=0):
    """Batches of similar length holding about `budget` padded tokens. Lengths are padded to a
    few fixed sizes: the Mac GPU backend compiles a graph per tensor shape."""
    buckets = collections.defaultdict(list)
    for i, r in enumerate(rows):
        buckets[(up(len(r[2]), 32), up(len(r[1]), 64))].append(i)
    out = []
    for (tgt, src), idx in sorted(buckets.items()):
        if shuffle:
            random.Random(seed * 100003 + tgt * 1000 + src).shuffle(idx)
        size = max(1, budget // (tgt + src // 2))
        out.extend(idx[at:at + size] for at in range(0, len(idx), size))
    if shuffle:
        random.Random(seed).shuffle(out)
    return out


def pad(seqs, dev, step=1):
    import torch
    n = up(max(len(s) for s in seqs), step)
    return torch.tensor([s + [PAD] * (n - len(s)) for s in seqs], dtype=torch.long, device=dev)


def train(args):
    import torch
    import torch.nn.functional as F
    d = pickle.load(open(os.path.join(args.data, "data.pkl"), "rb"))
    cfg = {"d": args.d, "heads": args.heads, "layers": args.layers, "dropout": args.dropout,
           "n_in": len(d["in_vocab"]), "n_out": d["n_out"],
           "enc_layers": args.enc_layers,
           "max_in": d["max_in"] + 64, "max_len": d["max_len"] + 64}
    dev = device()
    torch.manual_seed(0)
    model = build_model(cfg).to(dev)
    print(f"{sum(p.numel() for p in model.parameters()) / 1e6:.1f}M parameters on {dev}", flush=True)
    opt = torch.optim.AdamW(model.parameters(), lr=args.lr, betas=(0.9, 0.98), weight_decay=0.01)
    per_epoch = len(batches(d["train"], args.budget, False))
    total, step, start = per_epoch * args.epochs, 0, time.time()
    ckpt = os.path.join(args.data, "model.pt")
    first = 0
    if args.resume and os.path.exists(ckpt):
        state = torch.load(ckpt, map_location=dev)
        model.load_state_dict(state["model"])
        opt.load_state_dict(state["opt"])
        first, step = state["epoch"] + 1, state["step"]

    def lr_at(s):
        if s < args.warmup:
            return args.lr * (s + 1) / args.warmup
        return args.lr * (0.05 + 0.95 * 0.5 * (1 + math.cos(math.pi * (s - args.warmup) / max(1, total - args.warmup))))

    for epoch in range(first, args.epochs):
        model.train()
        seen = loss_sum = 0
        for b in batches(d["train"], args.budget, True, epoch):
            src, tgt = pad([d["train"][i][1] for i in b], dev, 64), pad([d["train"][i][2] for i in b] , dev, 32)
            for g in opt.param_groups:
                g["lr"] = lr_at(step)
            logits = model(src, tgt[:, :-1])  # target padded to 64k+1 is harmless
            loss = F.cross_entropy(logits.reshape(-1, logits.size(-1)), tgt[:, 1:].reshape(-1), ignore_index=PAD)
            opt.zero_grad(set_to_none=True)
            loss.backward()
            torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
            opt.step()
            step += 1
            n = int((tgt[:, 1:] != PAD).sum())
            seen += n
            loss_sum += loss.item() * n
            if step % args.log == 0:
                print(f"  step {step}/{total} loss {loss_sum / seen:.4f} {time.time() - start:.0f}s", flush=True)
        # teacher-forced dev: cards whose every token is the top prediction
        model.eval()
        right = cards = tok_right = toks = 0
        with torch.no_grad():
            for b in batches(d["dev"], args.budget, False):
                src, tgt = pad([d["dev"][i][1] for i in b], dev, 64), pad([d["dev"][i][2] for i in b], dev, 32)
                pred = model(src, tgt[:, :-1]).argmax(-1)
                mask = tgt[:, 1:] != PAD
                hit = (pred == tgt[:, 1:]) | ~mask
                right += int(hit.all(1).sum())
                cards += len(b)
                tok_right += int((hit & mask).sum())
                toks += int(mask.sum())
        print(f"epoch {epoch + 1}/{args.epochs} train loss {loss_sum / seen:.4f}  dev token acc "
              f"{tok_right / max(1, toks):.4f}  dev teacher-forced exact {right}/{cards}  "
              f"{time.time() - start:.0f}s", flush=True)
        torch.save({"model": model.state_dict(), "opt": opt.state_dict(), "cfg": cfg, "epoch": epoch, "step": step}, ckpt)


def build_jobs(args, d, tasks):
    """-> (ab, [(task id, input as text tokens and output-vocabulary ids, slots)], skipped count)"""
    out_vocab = Vocab({}, 1)
    out_vocab.itos = [tuple(x) if isinstance(x, (list, tuple)) else x for x in d["out_vocab"]]
    out_vocab.stoi = {x: i for i, x in enumerate(out_vocab.itos)}

    def encode(symbols):
        ids = out_ids(symbols, out_vocab)
        return None if ids is None else apply_merges(ids, d["merge_rounds"])

    ret = Retriever(d["entries"])
    t = pickle.load(open(os.path.join(args.corpus, "templates.pkl"), "rb"))
    ab = M.Abstractor(t["subtypes"], t["pips"], t.get("counters", ()))
    infos, skipped = [], 0
    for task in tasks:
        info = card_input(ab, task["name"], task["card"], getattr(args, "task", None) or "ir")
        if info is None:
            skipped += 1
            continue
        if not args.leave_out:
            info["group"] = None  # held-out cards and their reprints are not in the retrieval set
        if task.get("result") is not None:
            info["toks"] = info["toks"] + attempt_block(ab, info, task["name"], task.get("attempt_ir"), task["result"], encode)
        elif task.get("attempt"):
            info["toks"] = info["toks"] + attempt_tokens(task["attempt"], task["name"])
        infos.append((task["id"], info))
    near = ret.nearest(sorted({l[0] for _, info in infos for l in info["lines"]}))
    return ab, [(tid, (info["toks"] + ret.context(info, near, encode))[:d["max_in"]], info["slots"])
                for tid, info in infos], skipped


def finish(ab, itos, expand, ids, slots):
    """Output ids -> concrete IR, or a reason string."""
    try:
        made = ab.instantiate(parse([tuple(itos[b]) for i in ids for b in expand.get(i, [i])]), slots)
    except (ValueError, TypeError, IndexError, KeyError) as e:
        return "malformed: " + (str(e).split(" inside")[0] if isinstance(e, ValueError) else type(e).__name__)
    return made if made is not None else "unfillable slot"


def predict(args):
    import torch
    d = pickle.load(open(os.path.join(args.data, "data.pkl"), "rb"))
    state = torch.load(os.path.join(args.data, args.model), map_location="cpu")
    cfg, dev = state["cfg"], device()
    model = build_model(cfg).to(dev)
    model.load_state_dict(state["model"])
    model.eval()
    in_stoi = {t: i for i, t in enumerate(d["in_vocab"])}
    itos, expand = d["out_vocab"], d["expand"]
    tasks = json.load(open(args.tasks))
    if args.limit:
        tasks = tasks[:args.limit]
    os.makedirs(os.path.join(args.out, "pred"), exist_ok=True)
    for task in tasks:
        path = os.path.join(args.out, "pred", task["id"] + ".json")
        if os.path.exists(path):
            os.remove(path)
    why = collections.Counter()
    symbols_of = {i: [tuple(itos[b]) for b in expand.get(i, [i])] for i in range(len(SPECIAL), d["n_out"])}
    schema = load_schema(args.data, d) if args.schema else None
    ab, mixed, why["no units"] = build_jobs(args, d, tasks)
    jobs = [(tid, src_ids(src, in_stoi, d["n_out"]), slots) for tid, src, slots in mixed]
    jobs.sort(key=lambda j: len(j[1]))
    conf, start = [], time.time()
    with torch.no_grad():
        for at in range(0, len(jobs), args.batch):
            chunk = jobs[at:at + args.batch]
            src = pad([j[1] for j in chunk], dev, 64)
            memory = model.encode(src)
            tok = torch.full((len(chunk),), BOS, dtype=torch.long, device=dev)
            rows, cache = [], None
            logp, low = [0.0] * len(chunk), [0.0] * len(chunk)
            states = [((), False) for _ in chunk]
            done = [False] * len(chunk)
            for at_pos in range(cfg["max_len"] - 1):
                logits, cache = model.step(memory, src, tok, at_pos, cache)
                scores = torch.log_softmax(logits, -1)
                top_v, top_i = scores.topk(1 if args.free else 40 if schema else 12, -1)
                top_v, top_i, chosen = top_v.tolist(), top_i.tolist(), []
                for r in range(len(chunk)):
                    if done[r]:
                        chosen.append(PAD)
                        continue
                    pick = None
                    for v, i in zip(top_v[r], top_i[r]):
                        if args.free:
                            pick = (v, i, None)
                            break
                        if i == EOS:
                            if states[r][1]:
                                pick = (v, i, states[r])
                                break
                            continue
                        new = advance_token(states[r], symbols_of[i], schema) if i >= len(SPECIAL) else None
                        if new is not None:
                            pick = (v, i, new)
                            break
                    if pick is None:  # nothing structurally valid among the likeliest tokens
                        done[r] = True
                        chosen.append(PAD)
                        continue
                    logp[r] += pick[0]
                    low[r] = min(low[r], pick[0])
                    states[r] = pick[2]
                    chosen.append(pick[1])
                    done[r] = pick[1] == EOS
                tok = torch.tensor(chosen, dtype=torch.long, device=dev)
                rows.append(tok)
                if all(done):
                    break
            seq = torch.stack([torch.full_like(tok, BOS)] + rows, 1)
            for (tid, _, slots), row, lp, lo in zip(chunk, seq.tolist(), logp, low):
                ids = row[1:row.index(EOS)] if EOS in row else None  # padding only follows the end
                if ids is None:
                    why["no end"] += 1
                    continue
                made = finish(ab, itos, expand, ids, slots)
                if isinstance(made, str):
                    why[made] += 1
                    continue
                json.dump(made, open(os.path.join(args.out, "pred", tid + ".json"), "w"))
                conf.append(f"{tid} {math.exp(lp):.4f} neural min={math.exp(lo):.4f}")
                why["answered"] += 1
            print(f"  {min(at + args.batch, len(jobs))}/{len(jobs)} {time.time() - start:.0f}s", file=sys.stderr, flush=True)
    open(os.path.join(args.out, "conf_neural.txt"), "w").write("\n".join(conf) + "\n")
    print(f"tasks {len(tasks)}: " + ", ".join(f"{k} {v}" for k, v in sorted(why.items())), file=sys.stderr)


SELF_REF = re.compile(r"\bthis (?:creature|permanent|artifact|enchantment|land|spell|card|aura|equipment|vehicle|"
                      r"saga|planeswalker|battle|class|case|room|token)\b")


def text_tokens(text, name):
    low = text.lower().replace(name.lower(), "~")
    short = name.split(",")[0].lower()
    if short != name.lower() and len(short) > 3:
        low = low.replace(short, "~")
    return re.findall(r"\w+|[^\w\s]", SELF_REF.sub("~", low).replace("−", "-"))


def render_similarity(card_text, name, rendered):
    """How closely the engine's rendering of an IR reads like the card (0..1). Needs no
    reference IR, so it is available for cards the compiler cannot parse."""
    want = text_tokens(" ".join(u[0] for u in M.card_units(card_text)), name)
    got = text_tokens(" ".join(L.unreminded(l) for l in rendered.split("\n") if not M.META.match(l)), name)
    return difflib.SequenceMatcher(None, want, got, autojunk=False).ratio()


def selfcheck(args):
    """Load every answer in the engine, render it back to rules text, compare with the card."""
    import ir_loo_eval as E
    corpus = L.Corpus(args.corpus)
    tasks = json.load(open(os.path.join(args.out, "tasks.json")))
    batch = []
    for t in tasks:
        path = os.path.join(args.out, "pred", t["id"] + ".json")
        if os.path.exists(path):
            batch.append({"id": t["id"], "ir": L.inflate_pred(corpus, t["name"], json.load(open(path)))})
    res = E.load_batch(batch)
    out = {}
    for t in tasks:
        r = res.get(t["id"])
        if r is None:
            continue
        ok = r.get("stage") == "ok"
        out[t["id"]] = {"loads": ok, "similarity": render_similarity(t["card"], t["name"], r["text"]) if ok else 0.0,
                        "text": r.get("text", ""), "error": r.get("error", "")[:200]}
    json.dump(out, open(os.path.join(args.out, "selfcheck.json"), "w"), indent=1)
    print(f"answers {len(batch)}, load {sum(v['loads'] for v in out.values())}")
    path = os.path.join(args.out, "scores.json")
    if not os.path.exists(path):
        return
    exact = {r["id"]: r["exact"] for r in json.load(open(path)) if r["has_pred"]}
    same = {r["id"]: r["text_same"] for r in json.load(open(path)) if r["has_pred"]}
    conf = {}
    for l in open(os.path.join(args.out, "conf_neural.txt")):
        p = l.split()
        if len(p) >= 2:
            conf[p[0]] = float(p[1])
    print(f"exact {sum(exact.values())}/{len(tasks)} at full coverage")
    for label, key in (("rendering similarity", lambda i: out.get(i, {}).get("similarity", 0.0)),
                       ("model probability", lambda i: conf.get(i, 0.0)),
                       ("both", lambda i: min(out.get(i, {}).get("similarity", 0.0), 0.5 + conf.get(i, 0.0) / 2))):
        print(f"  abstain below a threshold on {label}:")
        for th in (0.0, 0.5, 0.8, 0.9, 0.95, 0.98, 1.0):
            ids = [i for i in exact if key(i) >= th]
            if ids:
                print(f"    >= {th:.2f}: answered {len(ids)} ({len(ids) / len(tasks):.1%}), exact {sum(exact[i] for i in ids)} "
                      f"({sum(exact[i] for i in ids) / len(ids):.1%}), same engine text as reference {sum(same[i] for i in ids)}")


def rerank(args):
    """Among a card's candidate answers, keep the one whose engine rendering reads most like the
    card (ties: the likelier one). Writes <out>_rr with the usual pred/ and conf file."""
    import ir_loo_eval as E
    corpus = L.Corpus(args.corpus)
    tasks = json.load(open(os.path.join(args.out, "tasks.json")))
    dest = args.out.rstrip("/") + "_rr"
    os.makedirs(os.path.join(dest, "pred"), exist_ok=True)
    batch, cands, used = [], {}, []
    for t in tasks:
        path = os.path.join(args.out, "cand", t["id"] + ".json")
        if not os.path.exists(path):
            continue
        used.append(t)
        cands[t["id"]] = json.load(open(path))
        for k, c in enumerate(cands[t["id"]]):
            batch.append({"id": f"{t['id']}#{k}", "ir": L.inflate_pred(corpus, t["name"], c["ir"])})
    res = E.load_batch(batch)
    conf, moved, n_cand = [], 0, 0
    for t in used:
        best = None
        for k, c in enumerate(cands[t["id"]]):
            r = res.get(f"{t['id']}#{k}", {})
            if r.get("stage") != "ok":
                continue
            n_cand += 1
            key = (round(render_similarity(t["card"], t["name"], r["text"]), 3), c["logp"])
            if best is None or key > best[0]:
                best = (key, k, c)
        path = os.path.join(dest, "pred", t["id"] + ".json")
        if best is None:
            if os.path.exists(path):
                os.remove(path)
            continue
        moved += best[1] != 0
        json.dump(best[2]["ir"], open(path, "w"))
        conf.append(f"{t['id']} {math.exp(best[2]['logp']):.4f} reranked")
    json.dump(used, open(os.path.join(dest, "tasks.json"), "w"))
    open(os.path.join(dest, "conf_neural.txt"), "w").write("\n".join(conf) + "\n")
    print(f"cards {len(used)}, loadable candidates {n_cand}, answers {len(conf)}, switched away from the first choice {moved}")


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("mode", choices=["data", "train", "predict", "check", "rerank", "fixdata"])
    ap.add_argument("--corpus")
    ap.add_argument("--data")
    ap.add_argument("--out")
    ap.add_argument("--test")
    ap.add_argument("--dev")
    ap.add_argument("--synth", help="data: JSONL of recombined cards from ir_synth_cards.py")
    ap.add_argument("--para", help="data: JSONL of reworded cards {name, card_text, orig_text, ir, source}")
    ap.add_argument("--task", choices=["ir", "text", "fix"], help="predict: what to ask the model for")
    ap.add_argument("--fix", help="data: JSONL of mutated cards whose rendering serves as a wrong attempt at the source card")
    ap.add_argument("--keep", type=int, default=30000, help="fixdata: earlier training rows to keep")
    ap.add_argument("--repeat", type=int, default=3, help="fixdata: copies of each fix example")
    ap.add_argument("--schema", action="store_true", help="predict: only allow keys and values the IR permits where they stand")
    ap.add_argument("--para-repeat", type=int, default=4, help="data: copies of each reworded card, which are few")
    ap.add_argument("--dev-n", type=int, default=500)
    ap.add_argument("--tasks")
    ap.add_argument("--limit", type=int, default=0)
    ap.add_argument("--max-len", type=int, default=384)
    ap.add_argument("--max-in", type=int, default=640)
    ap.add_argument("--d", type=int, default=384)
    ap.add_argument("--heads", type=int, default=6)
    ap.add_argument("--layers", type=int, default=6)
    ap.add_argument("--dropout", type=float, default=0.1)
    ap.add_argument("--epochs", type=int, default=40)
    ap.add_argument("--budget", type=int, default=8000, help="padded target tokens per batch")
    ap.add_argument("--lr", type=float, default=6e-4)
    ap.add_argument("--warmup", type=int, default=800)
    ap.add_argument("--batch", type=int, default=64)
    ap.add_argument("--resume", action="store_true")
    ap.add_argument("--leave-out", action="store_true", help="predict: the tasks are corpus cards; hide their own lines")
    ap.add_argument("--model", default="model.pt")
    ap.add_argument("--free", action="store_true", help="predict: no grammar constraint on decoding")
    ap.add_argument("--log", type=int, default=100)
    ap.add_argument("--enc-layers", type=int, default=3)
    ap.add_argument("--merge-rounds", type=int, default=60)
    ap.add_argument("--merges-per-round", type=int, default=64)
    ap.add_argument("--merge-min", type=int, default=40)
    a = ap.parse_args()
    {"data": make_data, "train": train, "predict": predict, "check": selfcheck, "rerank": rerank, "fixdata": fix_data}[a.mode](a)
