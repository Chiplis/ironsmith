#!/usr/bin/env python3
"""A local, deterministic model that writes card IR: example-based templates.

No network and no neural model: every rules text in the corpus is abstracted into a pattern
with typed slots (numbers, mana costs, colours, subtypes, the card's self-reference), and the
compiler's IR for it is abstracted the same way. A new card is answered by finding its
pattern and re-instantiating the IR with the card's own slot values: the whole card as one
pattern first, then line by line, then a line as head clause (trigger or cost) plus effect
text. It abstains when it has no pattern, when the corpus instances of a pattern are not
explained by one template, or when fewer than --min-support cards back it.

  build   --corpus DIR                       learn templates from DIR/index.pkl -> DIR/templates.pkl
  predict --corpus DIR --out DIR             answer every task in DIR/tasks.json (leave-one-out:
                                             the task's own card and reprints are excluded)
"""
import argparse, collections, json, os, pickle, re, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ir_loo_eval as E
import ir_loo_lines as L

NUMBER_WORDS = {w: i for i, w in enumerate(
    "zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen "
    "sixteen seventeen eighteen nineteen twenty".split())}
WORD_OF = {v: w for w, v in NUMBER_WORDS.items()}
COLORS = {"white": ("White", 1), "blue": ("Blue", 2), "black": ("Black", 4), "red": ("Red", 8), "green": ("Green", 16)}
MANA_NAMES = {"{W}": "White", "{U}": "Blue", "{B}": "Black", "{R}": "Red", "{G}": "Green", "{C}": "Colorless"}
SELF = (r"[Tt]his (?:creature|permanent|artifact|enchantment|land|spell|card|Aura|Equipment|Vehicle|Saga|"
        r"planeswalker|battle|Class|Case|Room|token|Spacecraft|Fortification)")
CARD_TYPES = {"creature": "Creature", "creatures": "Creature", "artifact": "Artifact", "artifacts": "Artifact",
              "enchantment": "Enchantment", "enchantments": "Enchantment", "land": "Land", "lands": "Land",
              "planeswalker": "Planeswalker", "planeswalkers": "Planeswalker", "instant": "Instant",
              "instants": "Instant", "sorcery": "Sorcery", "sorceries": "Sorcery", "battle": "Battle", "battles": "Battle"}
KEYWORDS = ["first strike", "double strike", "flying", "deathtouch", "haste", "hexproof", "indestructible",
            "lifelink", "menace", "reach", "trample", "vigilance", "defender", "shroud", "fear", "intimidate",
            "skulk", "prowess", "flash"]
MARK = "\u0001"
NAME = "\u0002"  # stands in for the card's own name while the shared pattern regex runs
TOKEN = re.compile(MARK + r"([NMCSTRYAQ])([\d,]+)([#lkponwdct]*)" + MARK)


def camel(words):
    return "".join(w.capitalize() for w in words.split())


def slots_used(template):
    """Slot indices a template refers to (walking the structure: JSON text escapes the marker)."""
    used = set()

    def go(v):
        if isinstance(v, dict):
            for x in v.values():
                go(x)
        elif isinstance(v, list):
            for x in v:
                go(x)
        elif isinstance(v, str) and MARK in v:
            for _, idx, _ in TOKEN.findall(v):
                used.update(int(i) for i in idx.split(","))

    go(template)
    return used


def subtype_table():
    subs = set()
    for c in json.load(open(os.path.join(E.REPO, "cards.json"))):
        tl = c.get("type_line") or ""
        if "—" in tl:
            for w in tl.split("—", 1)[1].replace("//", " ").split():
                if w[:1].isupper() and w.isalpha() and len(w) > 2:
                    subs.add(w)
    # a second face's type line ("Instant // Creature — Elf") must not turn card types into subtypes
    return subs - {"Creature", "Artifact", "Enchantment", "Land", "Instant", "Sorcery", "Planeswalker", "Battle",
                   "Legendary", "Basic", "Snow", "Token", "Kindred", "Tribal", "World", "Host", "Ongoing"}


def symbols(cost):
    return re.findall(r"\{[^}]+\}", cost)


class Abstractor:
    """Text and IR abstraction. `coarse` adds card types, keyword abilities and counter kinds
    as slots; it is only consulted when the precise pattern has no answer."""

    def __init__(self, subtypes, pips, counters=()):
        self.subtypes = {s.lower(): s for s in subtypes}
        self.pips = pips  # mana symbol -> pip JSON text
        self.counters = {c.lower(): c for c in counters}
        alt = "|".join(sorted((re.escape(s) for s in subtypes), key=len, reverse=True))
        base = (r"(?P<K>[+\-−]\d+/[+\-−]\d+ counters?)"
                r"|(?P<R>" + NAME + r"[FHfh]" + NAME + "|" + SELF + r")"
                r"|(?P<M>(?:\{(?![TQE]\})[^}]+\})+)"
                r"|(?P<N>[+\-−]?\d+)"
                r"|\b(?P<W>" + "|".join(NUMBER_WORDS) + r")\b"
                r"|\b(?P<C>[Ww]hite|[Bb]lue|[Bb]lack|[Rr]ed|[Gg]reen)\b"
                r"|\b(?P<S>" + alt + r")(?P<P>s?)\b")
        extra = (r"|\b(?P<A>(?i:" + "|".join(KEYWORDS) + r"))\b"
                 r"|\b(?P<Y>(?i:" + "|".join(sorted(CARD_TYPES, key=len, reverse=True)) + r"))\b")
        if self.counters:
            extra += r"|\b(?P<Q>(?i:" + "|".join(sorted(map(re.escape, self.counters), key=len, reverse=True)) + r"))(?= counters?\b)"
        self.regex = {(coarse, loose): re.compile(base + (extra if coarse else ""), re.I if loose else 0)
                      for coarse in (False, True) for loose in (False, True)}
        self.names = {}

    def rx(self, coarse=False, loose=False):
        return self.regex[(coarse, loose)]

    def mark_names(self, text, name, loose=False):
        """Swap the card's own name for a sentinel so one compiled regex serves every card."""
        if name not in self.names:
            full, short = name, name.split(",")[0].split(" // ")[0]
            forms = [(full, "F")] + ([(short, "H")] if short != full and len(short) > 2 else [])
            self.names[name] = (forms, re.compile("|".join(re.escape(f) for f, _ in forms), re.I)) if len(full) > 2 else ([], None)
        forms, rx = self.names[name]
        if not forms:
            return text
        if not loose:
            for form, code in forms:
                text = text.replace(form, NAME + code + NAME)
            return text
        by_lower = {f.lower(): c for f, c in forms}

        def sub(m):
            code = by_lower[m.group(0).lower()]
            return NAME + (code.lower() if m.group(0) == m.group(0).lower() else code) + NAME

        return rx.sub(sub, text)

    def slot(self, m, name):
        """-> (kind, value, surface)."""
        g = m.groupdict()
        if g["R"]:
            if g["R"].startswith(NAME):
                code = g["R"][1]
                form = name if code in "Ff" else name.split(",")[0].split(" // ")[0]
                return ("R", ("name:" if code in "Ff" else "short:") + form.lower(), form.lower() if code.islower() else form)
            return ("R", g["R"].lower(), g["R"])
        if g["M"]:
            return ("M", g["M"].upper(), g["M"])
        if g["N"]:
            return ("N", int(g["N"].replace("−", "-").lstrip("+")), g["N"])
        if g["W"]:
            return ("N", NUMBER_WORDS[g["W"].lower()], g["W"])
        if g["C"]:
            return ("C", g["C"].lower(), g["C"])
        if g["S"]:
            return ("S", self.subtypes[g["S"].lower()], m.group(0))
        if g.get("A"):
            return ("A", g["A"].lower(), g["A"])
        if g.get("Y"):
            return ("Y", CARD_TYPES[g["Y"].lower()], g["Y"])
        return ("Q", self.counters[g["Q"].lower()], g["Q"])

    def text(self, text, name, coarse=False):
        """-> (pattern, slots); slots are [type, value, surface] in reading order."""
        slots = []

        def sub(m):
            if m.group("K"):
                return m.group(0)
            kind, value, surface = self.slot(m, name)
            slots.append([kind, value, surface])
            if kind == "M":
                # a variable cost ({X}) is a different construct from a fixed one
                return "<MX>" if "{X}" in value else "<M>"
            if kind == "N":
                # 0, 1 and negatives read and compile differently from "two or more"
                return "<N>" if value >= 2 else f"<N{value}>" if value >= -1 else "<N-->"
            if kind != "R":
                return f"<{kind}>"
            # "this creature", the full name and the short name are recorded differently
            return "~" if value.startswith("this ") else ("~name" if value.startswith("name:") else "~short")

        return L.canon(self.rx(coarse).sub(sub, self.mark_names(text, name))), slots

    def mana_pips(self, cost):
        out = []
        for sym in symbols(cost):
            if sym not in self.pips:
                return None
            out.append(json.loads(self.pips[sym]))
        return out

    # --- IR side -------------------------------------------------------------------------
    def abstract_ir(self, ir, slots, name, coarse=False):
        """Replace slot values inside the IR by placeholders naming the slot index(es)."""
        by_value = collections.defaultdict(list)
        for i, (kind, value, _) in enumerate(slots):
            by_value[(kind, value)].append(i)
        mana, produced, single = {}, {}, {}
        for (k, v), idx in by_value.items():
            if k != "M":
                continue
            pips = self.mana_pips(v)
            if pips is not None:
                mana[json.dumps(pips, sort_keys=True)] = idx
            made = [MANA_NAMES.get(s) for s in symbols(v)]
            if made and all(made):
                produced[json.dumps(made)] = idx
                if len(made) == 1:
                    single[made[0]] = idx

        def ph(kind, idx, extra=""):
            return f"{MARK}{kind}{','.join(map(str, idx))}{extra}{MARK}"

        def go(v, key):
            if isinstance(v, dict):
                return {k: go(x, k) for k, x in v.items()}
            if isinstance(v, list):
                if key == "pips" and json.dumps(v, sort_keys=True) in mana:
                    return ph("M", mana[json.dumps(v, sort_keys=True)])
                if v and all(isinstance(x, str) for x in v) and json.dumps(v) in produced:
                    return ph("M", produced[json.dumps(v)], "o")
                return [go(x, key) for x in v]
            if isinstance(v, bool) or v is None:
                return v
            if isinstance(v, int):
                if "color" in key.lower():
                    for (k, val), idx in by_value.items():
                        if k == "C" and COLORS[val][1] == v:
                            return ph("C", idx, "#")
                    return v
                if ("N", v) in by_value and key != "id":
                    return ph("N", by_value[("N", v)])
                return v
            if isinstance(v, str):
                for (k, val), idx in by_value.items():
                    if (k == "C" and COLORS[val][0] == v) or (k == "S" and val == v):
                        return ph(k, idx)
                    if k == "R" and val.split(":", 1)[-1] == v.lower():
                        return ph("R", idx, "l" if v == v.lower() else "k")
                    if (k in "YQ" and val == v) or (k == "A" and camel(val) == v):
                        return ph(k, idx, "c")
                    if k == "A" and val.capitalize() == v:
                        return ph(k, idx, "t")
                if v in single:
                    return ph("M", single[v], "n")
                # schema identifiers ("One") and tags ("pumped_0") are not rules text
                if re.fullmatch(r"[A-Z][A-Za-z0-9]*", v) or " " not in v:
                    return v
                return self.abstract_string(v, slots, name, coarse)
            return v

        return go(ir, "")

    def abstract_string(self, s, slots, name, coarse=False):
        """Labels and display strings repeat the rules text: bind their surfaces to slots."""
        used = set()

        def sub(m):
            if m.group("K"):
                return m.group(0)
            got = self.slot(m, name)[:2]
            free = [i for i, (kind, value, _) in enumerate(slots) if i not in used and (kind, value) == got]
            # "Mount" and "Mounts" are one slot value: bind to the occurrence written the same way
            free.sort(key=lambda i: slots[i][2].lower() != m.group(0).lower())
            for i in free[:1]:
                kind, value, surface = slots[i]
                used.add(i)
                style = "l" if m.group(0) == m.group(0).lower() else "k"
                if kind == "N":
                    text_is_word = not re.search(r"\d", surface)
                    if m.group("N") and text_is_word:
                        style = "d"  # the label writes digits where the card writes a word
                    elif m.group("W") and not text_is_word:
                        style = "w"
                return f"{MARK}T{i}{style}{MARK}"
            return m.group(0).replace(NAME, "")

        # labels are often lowercased, so match the card's own surfaces case-insensitively
        out = self.rx(coarse, loose=True).sub(sub, self.mark_names(s, name, loose=True))
        return out if NAME not in out else s

    def instantiate(self, abs_ir, slots):
        """-> concrete IR, or None when a placeholder cannot be filled unambiguously."""
        ok = [True]

        def value_of(kind, idx, extra):
            vals = {slots[i][1] for i in idx}
            if len(vals) != 1:
                ok[0] = False
                return None
            v = vals.pop()
            if kind == "M":
                if "o" in extra or "n" in extra:
                    made = [MANA_NAMES.get(s) for s in symbols(v)]
                    if not made or not all(made) or ("n" in extra and len(made) != 1):
                        ok[0] = False
                        return None
                    return made[0] if "n" in extra else made
                pips = self.mana_pips(v)
                if pips is None:
                    ok[0] = False
                return pips
            if kind == "C":
                return COLORS[v][1] if "#" in extra else COLORS[v][0]
            if kind == "R":
                surface = slots[idx[0]][2]
                return surface.lower() if "l" in extra else surface
            if kind == "A":
                return v.capitalize() if "t" in extra else camel(v)
            return v

        def text_sub(m):
            if m.group(1) != "T" or int(m.group(2)) >= len(slots):
                ok[0] = False
                return ""
            kind, value, surface = slots[int(m.group(2))]
            if "d" in m.group(3):
                return str(value)
            if "w" in m.group(3):
                if value not in WORD_OF:
                    ok[0] = False
                    return ""
                return WORD_OF[value]
            return surface.lower() if "l" in m.group(3) else surface

        def go(v):
            if isinstance(v, dict):
                return {k: go(x) for k, x in v.items()}
            if isinstance(v, list):
                return [go(x) for x in v]
            if isinstance(v, str) and MARK in v:
                whole = TOKEN.fullmatch(v)
                if whole and whole.group(1) != "T":
                    idx = [int(i) for i in whole.group(2).split(",")]
                    if max(idx) >= len(slots):
                        ok[0] = False
                        return None
                    return value_of(whole.group(1), idx, whole.group(3))
                return TOKEN.sub(text_sub, v)
            return v

        out = go(abs_ir)
        return out if ok[0] else None


def learn_pips(cards):
    table = collections.defaultdict(collections.Counter)
    for c in cards:
        m = re.search(r"^Mana cost: (.*)$", c["card_text"], re.M)
        pips = ((c["header"].get("mana_cost") or {}).get("pips")) if isinstance(c["header"].get("mana_cost"), dict) else None
        if not m or not pips:
            continue
        syms = symbols(m.group(1).upper())
        if len(syms) == len(pips):
            for s, p in zip(syms, pips):
                table[s][json.dumps(p, sort_keys=True)] += 1
    return {s: cnt.most_common(1)[0][0] for s, cnt in table.items()}


META = re.compile(r"^(Mana cost|Type|Power/Toughness|Loyalty|Defense|Color indicator|First printed set):")


def card_units(card_text):
    """Rules lines as (text without reminder, had reminder text); bullets join their header."""
    units = []
    for line in card_text.split("\n"):
        if META.match(line):
            continue
        had = bool(re.search(r"\([^)]*\)", line))
        text = L.unreminded(line)
        if not text:
            continue
        if text.startswith("•") and units:
            units[-1] = (units[-1][0] + " " + text, units[-1][1] or had)
        else:
            units.append((text, had))
    return units


def card_kind(card_text):
    """The same keyword line lowers differently on a spell and on a permanent (Suspend, Flash)."""
    m = re.search(r"^Type: (.*)$", card_text, re.M)
    return "spell" if m and re.search(r"\b(Instant|Sorcery)\b", m.group(1).split("—")[0]) else "permanent"


def unit_key(ab, unit, name, kind="", coarse=False):
    """Reminder text changes what the compiler records, so it is part of the pattern."""
    pattern, slots = ab.text(unit[0], name, coarse)
    return pattern + (" (r)" if unit[1] else "") + (f" @{kind}" if kind else ""), slots


def label_groups(card):
    """[(source text, [abilities])] per rules line, in order."""
    abilities = card["ir"].get("abilities") or []
    groups = []
    for ai, label in enumerate(card["labels"]):
        if ai >= len(abilities):
            break
        if groups and groups[-1][0] == label:
            groups[-1][1].append(abilities[ai])
        else:
            groups.append((label, [abilities[ai]]))
    return groups


# "that player", "it", "those creatures": what they mean is set by the head clause
ANAPHORA = re.compile(r"\b(that|those|it|its|they|them|their|he|she|him|his|her|this way|the rest|each of)\b", re.I)
TRIGGER = re.compile(r"^((?:[A-Z][A-Za-z' -]{1,30} — )?(?:When|Whenever|At) [^,]*(?:, if [^,]*)?), (.+)$")
COST = re.compile(r"^([^:\"“]{1,80}): (.+)$")
SHELL_ONLY = {"Triggered": {"effects", "trigger", "choices", "intervening_if", "presentation_label"},
              "Activated": {"effects", "timing", "mana_cost", "choices"}}


def split_clause(text):
    """A triggered or activated rules line as (kind, head clause, effect text), else None.

    The head of a trigger carries its ability word ("Landfall — ") and intervening "if".
    Only plain shapes compose safely: an activation restriction changes the ability outside
    the part its own words sit in, and sentences in one effect are linked ("If you do, ...").
    """
    if "Activate " in text or "activate " in text or re.search(r"[.!?] ", text.rstrip()):
        return None
    m = TRIGGER.match(text)
    if m:
        if re.match(r"(if|unless) ", m.group(2), re.I) or ANAPHORA.search(m.group(2)):
            return None
        return ("Triggered", m.group(1), m.group(2))
    if " — " in text:
        return None
    m = COST.match(text)
    if m:
        return None if ANAPHORA.search(m.group(2)) else ("Activated", m.group(1), m.group(2))
    return None


def split_ability(ability, kind):
    """-> (shell, body): the ability without its effect program, and that program."""
    inner = ability.get("kind", {}).get(kind) if isinstance(ability.get("kind"), dict) else None
    if not isinstance(inner, dict) or set(inner) - SHELL_ONLY[kind] or set(ability) - {"functional_zones", "kind"}:
        return None
    effects = inner.get("effects")
    if not isinstance(effects, dict) or set(effects) != {"segments"}:
        return None
    shell = json.loads(json.dumps(ability))
    shell_inner = shell["kind"][kind]
    shell_inner["effects"] = {}
    # both halves record the zone the ability works from; they must agree to be joined
    body = {"segments": effects["segments"], "functional_zones": ability.get("functional_zones")}
    if "choices" in shell_inner:
        body["choices"] = shell_inner.pop("choices")
    return shell, body


def join_ability(shell, body, kind):
    if shell.get("functional_zones") != body.get("functional_zones"):
        return None
    out = json.loads(json.dumps(shell))
    inner = out["kind"][kind]
    inner["effects"] = {"segments": body["segments"]}
    if "choices" in body:
        inner["choices"] = body["choices"]
    return out


def attribute(card, units, plain):
    """Pair each rules line with the part of the card's IR it produced, or None if unclear.

    A fragment may hold "abilities", "spell_effect" and "top_level" (card-level fields such as
    an Aura's attach filter or an alternative casting cost).
    """
    ir = card["ir"]
    groups = label_groups(card)
    extras = {k: v for k, v in ir.items() if k not in ("abilities", "spell_effect")}
    diff = {k: v for k, v in extras.items() if plain.get(k) != v}
    if set(plain) - set(extras):
        return None
    has_spell = "spell_effect" in ir
    texts = [u[0] for u in units]
    if "aura_attach_filter" in diff and has_spell:
        # an Aura: its "Enchant ..." line is the ability, the attach spell and the attach filter
        at = [i for i, t in enumerate(texts) if t.startswith("Enchant ")]
        if len(at) != 1 or len(units) != len(groups) or set(diff) != {"aura_attach_filter"}:
            return None
        for text, (label, _) in zip(texts, groups):
            if L.canon(L.mask_name(L.unreminded(label), card["name"])) != L.canon(L.mask_name(text, card["name"])):
                return None
        frags = [{"abilities": g} for _, g in groups]
        frags[at[0]]["spell_effect"] = ir["spell_effect"]
        frags[at[0]]["top_level"] = {"aura_attach_filter": diff["aura_attach_filter"]}
        return frags
    labels = {L.canon(L.mask_name(l, card["name"])) for l, _ in groups}
    loose = [i for i, t in enumerate(texts) if L.canon(L.mask_name(t, card["name"])) not in labels]
    frags = [{"abilities": g} for _, g in groups]
    spell_at = top_at = None
    if diff:
        # card-level fields come from the one line that is neither an ability nor the spell body
        costly = [i for i in loose if re.match(r"([A-Z][A-Za-z-]+ (\{|—|\d)|As an additional cost|You may )", texts[i])]
        if len(costly) != 1:
            return None
        top_at = costly[0]
        loose = [i for i in loose if i != top_at]
    if has_spell:
        if not groups and top_at is None:
            return [{"spell_effect": ir["spell_effect"]}] if len(units) == 1 else "joined"
        if len(loose) != 1:
            return None
        spell_at = loose[0]
    extra = sorted(((i, f) for i, f in ((spell_at, {"spell_effect": ir.get("spell_effect")}), (top_at, {"top_level": diff}))
                    if i is not None), key=lambda x: x[0])
    for i, f in extra:
        if i > len(frags):
            return None
        frags.insert(i, f)
    if len(frags) != len(units):
        return None
    # equal counts are not enough: every ability line must be the line the compiler labelled
    by_label = iter(groups)
    for text, f in zip(texts, frags):
        if set(f) == {"abilities"}:
            label = next(by_label)[0]
            if L.canon(L.mask_name(L.unreminded(label), card["name"])) != L.canon(L.mask_name(text, card["name"])):
                return None
    return frags


SPAN = re.compile(r"_l\d+_s\d+_e\d+")


def canonical(ir):
    """Values that vary per card but carry no meaning are made uniform before templating:
    runtime card ids, the source offsets inside helper tags, and 32-byte identity stamps.
    Which tags or stamps are equal to each other is preserved."""
    spans, stamps = {}, {}

    def go(v, key):
        if isinstance(v, dict):
            return {k: go(x, k) for k, x in v.items()}
        if isinstance(v, list):
            if len(v) == 32 and all(isinstance(x, int) and not isinstance(x, bool) for x in v):
                return [stamps.setdefault(tuple(v), len(stamps))] * 32
            return [go(x, key) for x in v]
        if isinstance(v, int) and not isinstance(v, bool) and key == "id":
            return 0
        if isinstance(v, str):
            return SPAN.sub(lambda m: spans.setdefault(m.group(0), f"_l0_s{len(spans)}_e0"), v)
        return v

    return go(ir, "")


def spell_sentences(units):
    """A spell body as [(sentence, starts a printed line after the first)]."""
    out = []
    for ui, (text, _) in enumerate(units):
        for si, sentence in enumerate(x for x in re.split(r"(?<=[.!?]) ", text) if x.strip()):
            out.append((sentence.strip(), ui > 0 and si == 0))
    return out


def sentence_key(ab, sentence, name, coarse):
    pattern, slots = ab.text(sentence[0], name, coarse)
    return ("^ " if sentence[1] else "") + pattern, slots


def reliable(tally, key):
    """One failing card can be another part's fault; repeated failure is this part's."""
    good, seen_in = tally.get(key, (0, 0))
    failed = seen_in - good
    return not (failed >= 2 and failed > 0.1 * seen_in)


LEVELS = ((False, ""), (True, "_c"))  # precise patterns, then ones with the extra slot kinds


def counter_kinds(cards):
    kinds = set()

    def go(v):
        if isinstance(v, dict):
            for k, x in v.items():
                if k == "counter_type" and isinstance(x, str) and re.fullmatch(r"[A-Z][a-z]+", x):
                    kinds.add(x)
                go(x)
        elif isinstance(v, list):
            for x in v:
                go(x)

    for c in cards:
        go(c["ir"])
    return sorted(kinds)


def build(args):
    corpus = L.Corpus(args.corpus)
    for card in corpus.cards:
        card["ir"] = canonical(card["ir"])
    subtypes, pips, counters = sorted(subtype_table()), learn_pips(corpus.cards), counter_kinds(corpus.cards)
    ab = Abstractor(subtypes, pips, counters)
    plain = json.loads(collections.Counter(
        json.dumps({k: v for k, v in c["ir"].items() if k not in ("abilities", "spell_effect")}, sort_keys=True)
        for c in corpus.cards).most_common(1)[0][0])
    tables = {k + sfx: collections.defaultdict(list)
              for k in ("whole", "lines", "heads", "bodies", "bodies_any", "sents") for _, sfx in LEVELS}
    attributed, spells = [], []

    def add(table, key, ci, ir, slots, name, coarse):
        tables[table][key].append((ci, json.dumps(ab.abstract_ir(ir, slots, name, coarse), sort_keys=True),
                                   slots, json.dumps(ir, sort_keys=True)))

    for ci, card in enumerate(corpus.cards):
        name, units = card["name"], card_units(card["card_text"])
        if not units:
            continue
        kind = card_kind(card["card_text"])
        frags = attribute(card, units, plain)
        if frags == "joined":
            line_units = [(" ".join(u[0] for u in units), any(u[1] for u in units))]
            frags = [{"spell_effect": card["ir"]["spell_effect"]}]
        else:
            line_units = units
        keyed = {}
        for coarse, sfx in LEVELS:
            keys = [unit_key(ab, u, name, kind, coarse) for u in units]
            add("whole" + sfx, " | ".join(k for k, _ in keys), ci, card["ir"], [s for _, sl in keys for s in sl], name, coarse)
            if not frags:
                continue
            keys = [unit_key(ab, u, name, kind, coarse) for u in line_units]
            keyed[sfx] = keys
            for u, (key, slots), f in zip(line_units, keys, frags):
                add("lines" + sfx, key, ci, f, slots, name, coarse)
                parts = split_clause(u[0]) if set(f) == {"abilities"} and len(f["abilities"]) == 1 and not u[1] else None
                halves = split_ability(f["abilities"][0], parts[0]) if parts else None
                if halves:
                    side, head, rest = parts
                    hp, hs = ab.text(head, name, coarse)
                    bp, bs = ab.text(rest, name, coarse)
                    add("heads" + sfx, (side, hp), ci, halves[0], hs, name, coarse)
                    add("bodies" + sfx, (side, bp), ci, halves[1], bs, name, coarse)
                    # the same effect text lowers alike under a trigger and under a cost
                    add("bodies_any" + sfx, bp, ci, halves[1], bs, name, coarse)
        if frags:
            attributed.append((card, keyed, frags))
        # a spell body is one IR segment per sentence; learn the sentences separately
        effect = card["ir"].get("spell_effect")
        if kind == "spell" and frags and isinstance(effect, dict) and set(effect) == {"segments"}:
            body = units if len(frags) != len(units) else [u for u, f in zip(units, frags) if set(f) == {"spell_effect"}]
            sentences = spell_sentences(body)
            if body and not any(u[1] for u in body) and len(sentences) == len(effect["segments"]):
                keyed_s = {}
                for coarse, sfx in LEVELS:
                    keyed_s[sfx] = [sentence_key(ab, sn, name, coarse) for sn in sentences]
                    for (key, slots), segment in zip(keyed_s[sfx], effect["segments"]):
                        add("sents" + sfx, key, ci, segment, slots, name, coarse)
                spells.append((card, keyed_s, effect["segments"]))
    t = {"subtypes": subtypes, "pips": pips, "counters": counters, "plain": plain,
         "names": [c["name"] for c in corpus.cards], **{k: dict(v) for k, v in tables.items()}}
    # Composability: a line pattern is only safe to assemble from if the cards it came from are
    # themselves reproduced by assembling their lines. A keyword whose abilities the compiler
    # files under a neighbouring line (Suspend) fails this and is then left to whole-card patterns.
    chooser = Chooser(ab, t["names"])
    for _, sfx in LEVELS:
        tally = collections.defaultdict(lambda: [0, 0])
        for card, keyed, frags in attributed:
            made = json.loads(json.dumps(plain))
            ok = True
            for (key, slots), f in zip(keyed[sfx], frags):
                fill, n = chooser.choose(t, "lines" + sfx, key, {card["name"]})
                part = fill(slots) if fill is not None else None
                if part is None:
                    ok = None  # nothing to learn: the line has no other backing
                    break
                if "abilities" in part:
                    made.setdefault("abilities", []).extend(part["abilities"])
                made.update(part.get("top_level", {}))
                if "spell_effect" in part:
                    made["spell_effect"] = part["spell_effect"]
            if ok is None:
                continue
            same = json.dumps(made, sort_keys=True) == json.dumps(card["ir"], sort_keys=True)
            for key, _ in keyed[sfx]:
                tally[key][0] += same
                tally[key][1] += 1
        t["composable" + sfx] = dict(tally)
    # the same self-check for sentences, on spells that have more than one
    for _, sfx in LEVELS:
        tally = collections.defaultdict(lambda: [0, 0])
        for card, keyed_s, segments in spells:
            if len(segments) < 2:
                continue
            made = []
            for key, slots in keyed_s[sfx]:
                fill, n = chooser.choose(t, "sents" + sfx, key, {card["name"]})
                part = fill(slots) if fill is not None else None
                if part is None:
                    made = None
                    break
                made.append(part)
            if made is None:
                continue
            same = json.dumps(made, sort_keys=True) == json.dumps(segments, sort_keys=True)
            for key, _ in keyed_s[sfx]:
                tally[key][0] += same
                tally[key][1] += 1
        t["sent_ok" + sfx] = dict(tally)
    pickle.dump(t, open(os.path.join(args.corpus, "templates.pkl"), "wb"))
    print(", ".join(f"{len(v)} {k}" for k, v in tables.items()) + " patterns", file=sys.stderr)


class Chooser:
    """Pick the template that explains a pattern's corpus instances.

    Two instances can abstract differently only because slot values coincide ("+2/+2" cannot
    tell its two numbers apart), so a template is judged by how many instances it reproduces
    when instantiated with their own slot values.
    """

    def __init__(self, ab, names, agree=0.97):
        self.ab, self.names, self.agree, self.cache = ab, names, agree, {}

    def explained(self, table, key, instances):
        if (table, key) not in self.cache:
            votes = collections.Counter(a for _, a, _, _ in instances)
            # a template with more separate placeholders says more: try those first
            cands = sorted(votes, key=lambda a: (-len(slots_used(json.loads(a))), -votes[a]))[:6]
            out = []
            for cand in cands:
                tpl = json.loads(cand)
                hits = set()
                for i, (_, a, slots, concrete) in enumerate(instances):
                    if a == cand:
                        hits.add(i)
                        continue
                    made = self.ab.instantiate(tpl, slots)
                    if made is not None and json.dumps(made, sort_keys=True) == concrete:
                        hits.add(i)
                out.append((tpl, hits))
            self.cache[(table, key)] = out
        return self.cache[(table, key)]

    def choose(self, t, table, key, banned):
        """-> (fill, support): fill(slots) instantiates the agreed template, or returns None."""
        instances = t[table].get(key, [])
        live = {i for i, inst in enumerate(instances) if self.names[inst[0]] not in banned}
        if not live:
            return None, 0
        best, n, backing = None, 0, set()
        for tpl, hits in self.explained(table, key, instances):
            got = hits & live
            if len(got) > n:
                best, n, backing = tpl, len(got), got
        if n < self.agree * len(live):  # the corpus does not agree with itself here: do not guess
            return None, 0
        # A slot generalises only if the backing cards show it varying. If every backing card
        # has the same value there, a coincidence ("+1/+1" next to "sacrifice one") cannot be
        # told from a real parameter, so the template holds for that value alone.
        witnessed = collections.defaultdict(set)
        for i in backing:
            for at, (kind, value, _) in enumerate(instances[i][2]):
                witnessed[at].add(value)
        used = slots_used(best)

        def fill(slots):
            if used and max(used) >= len(slots):
                return None
            # this covers slots the template ignores too: "costs {2} less" may hide a 2 that the
            # abstraction did not link, and only variation among the backing cards rules that out
            for at, (kind, value, _) in enumerate(slots):
                if value in witnessed[at]:
                    continue
                # a keyword ability carries rules of its own (lifelink and deathtouch work from
                # every zone, flying does not), so an unseen one never borrows another's template
                if len(witnessed[at]) < 2 or kind == "A":
                    return None
            return self.ab.instantiate(best, slots)

        return fill, n


def compose(t, ab, chooser, text, name, banned, coarse=False, sfx=""):
    """-> ({"abilities": [ability]}, support) built from a head-clause template and a body template."""
    parts = split_clause(text)
    if not parts:
        return None
    kind, head, rest = parts
    hp, hs = ab.text(head, name, coarse)
    bp, bs = ab.text(rest, name, coarse)
    fill_shell, hn = chooser.choose(t, "heads" + sfx, (kind, hp), banned)
    fill_body, bn = chooser.choose(t, "bodies" + sfx, (kind, bp), banned)
    # mana abilities are the exception: under a cost "Add {R}" is not an effect program at all
    if (fill_body is None or bn < 2) and not re.match(r"add\b", rest, re.I):
        fill_body, bn = chooser.choose(t, "bodies_any" + sfx, bp, banned)
    if fill_shell is None or fill_body is None:
        return None
    shell, body = fill_shell(hs), fill_body(bs)
    if shell is None or body is None:
        return None
    joined = join_ability(shell, body, kind)
    return ({"abilities": [joined]}, min(hn, bn)) if joined is not None else None


def answer_card(t, ab, chooser, name, card_text, banned, min_support):
    """-> (IR or None, route, support)."""
    units = card_units(card_text)
    if not units:
        return None, "abstain", 0
    kind = card_kind(card_text)
    for coarse, sfx in LEVELS:
        keys = [unit_key(ab, u, name, kind, coarse) for u in units]
        fill, n = chooser.choose(t, "whole" + sfx, " | ".join(k for k, _ in keys), banned)
        if fill is not None and n >= min_support:
            made = fill([s for _, sl in keys for s in sl])
            if made is not None:
                return made, "whole-card" + sfx, n

    def line(u):
        """One rules line -> (fragment, support, how), trying the most specific evidence first."""
        for coarse, sfx in LEVELS:
            key, slots = unit_key(ab, u, name, kind, coarse)
            fill, n = chooser.choose(t, "lines" + sfx, key, banned)
            good, seen_in = t.get("composable" + sfx, {}).get(key, (0, 0))
            failed = seen_in - good
            # one failing card can be another line's fault; repeated failure is this line's
            if fill is None or n < min_support or seen_in < 2 or (failed >= 2 and failed > 0.1 * seen_in):
                continue
            frag = fill(slots)
            if frag is not None:
                return frag, n, "line" + sfx
        if not u[1]:
            for coarse, sfx in LEVELS:
                got = compose(t, ab, chooser, u[0], name, banned, coarse, sfx)
                if got is not None and got[1] >= min_support:
                    return got[0], got[1], "composed" + sfx
        return None

    def assemble(units):
        parts, support, hows = [], 10 ** 9, set()
        for u in units:
            got = line(u)
            if got is None:
                return None
            parts.append(got[0])
            support = min(support, got[1])
            hows.add(got[2])
        out = json.loads(json.dumps(t["plain"]))
        seen = set()
        for f in parts:
            if "abilities" in f:
                out.setdefault("abilities", []).extend(f["abilities"])
            for k, v in list(f.get("top_level", {}).items()) + ([("spell_effect", f["spell_effect"])] if "spell_effect" in f else []):
                if k in seen:  # two lines claim the same card-level field: not composable
                    return None
                seen.add(k)
                out[k] = v
        route = ("composed" if any(h.startswith("composed") for h in hows) else "line-by-line") + \
                ("_c" if any(h.endswith("_c") for h in hows) else "")
        return out, route, support

    def by_sentence():
        """A spell whose body has no precedent as a whole: one segment per sentence."""
        out = json.loads(json.dumps(t["plain"]))
        body, support = [], 10 ** 9
        for u in units:
            got = line(u)
            if got is None or "spell_effect" in got[0]:
                body.append(u)
                continue
            if "abilities" in got[0]:
                out.setdefault("abilities", []).extend(got[0]["abilities"])
            for k, v in got[0].get("top_level", {}).items():
                if k in out and out[k] != t["plain"].get(k):
                    return None
                out[k] = v
            support = min(support, got[1])
        sentences = spell_sentences(body)
        if len(sentences) < 2 or any(u[1] for u in body):
            return None
        segments, numbered = [], 0
        for at, sentence in enumerate(sentences):
            # a later sentence that points back ("that creature", "its controller") is not separable
            if at > 0 and ANAPHORA.search(sentence[0]):
                return None
            segment = None
            for coarse, sfx in LEVELS:
                key, slots = sentence_key(ab, sentence, name, coarse)
                fill, n = chooser.choose(t, "sents" + sfx, key, banned)
                tally = t.get("sent_ok" + sfx, {})
                # a sentence seen only on its own has never been shown to compose: the compiler
                # wraps or hints some sentences differently once another one follows
                if fill is None or n < min_support or tally.get(key, (0, 0))[0] < 1 or not reliable(tally, key):
                    continue
                segment = fill(slots)
                if segment is not None:
                    support = min(support, n)
                    break
            if segment is None:
                return None
            numbered += bool(re.search(r'_\d+"', json.dumps(segment)))
            segments.append(segment)
        if numbered > 1:  # tag numbers run across the card; two numbered sentences need renumbering
            return None
        out["spell_effect"] = {"segments": segments}
        return out, "sentences", support

    got = assemble(units)
    if got is None and len(units) > 1:
        # an instant or sorcery whose whole text is one spell body
        got = assemble([(" ".join(u[0] for u in units), any(u[1] for u in units))])
        if got is not None and "spell_effect" not in got[0]:
            got = None
    if got is None and kind == "spell":
        got = by_sentence()
    return got if got is not None else (None, "abstain", 0)


def predict(args):
    t = pickle.load(open(os.path.join(args.corpus, "templates.pkl"), "rb"))
    ab = Abstractor(t["subtypes"], t["pips"], t.get("counters", ()))
    chooser = Chooser(ab, t["names"])
    tasks = json.load(open(os.path.join(args.out, "tasks.json")))
    os.makedirs(os.path.join(args.out, "pred"), exist_ok=True)
    conf, how = [], collections.Counter()
    for task in tasks:
        banned = set(task.get("banned", [])) | {task["name"]}
        answer, route, support = answer_card(t, ab, chooser, task["name"], task["card"], banned, args.min_support)
        how[route] += 1
        path = os.path.join(args.out, "pred", task["id"] + ".json")
        if answer is None:
            if os.path.exists(path):
                os.remove(path)
            continue
        json.dump(answer, open(path, "w"))
        conf.append(f"{task['id']} 0.99 {route} support={support}")
    open(os.path.join(args.out, "conf_local.txt"), "w").write("\n".join(conf) + "\n")
    print(f"tasks {len(tasks)}: " + ", ".join(f"{k} {v}" for k, v in sorted(how.items())), file=sys.stderr)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("mode", choices=["build", "predict"])
    ap.add_argument("--corpus", required=True)
    ap.add_argument("--out")
    ap.add_argument("--min-support", type=int, default=2,
                    help="independent corpus cards that must agree on a pattern before it is used")
    a = ap.parse_args()
    {"build": build, "predict": predict}[a.mode](a)
