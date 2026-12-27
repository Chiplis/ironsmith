"""Audit lowered Ironsmith references, differential probes and resolution boundaries.

cargo run --profile test-fast -p ironsmith-tools --example export_reference_probes -- cards.json > base.jsonl
Repeat with --extra-faces after cards.json, redirecting to faces.jsonl.
python3 scripts/audit_card_references.py base.jsonl faces.jsonl > findings.csv

Candidates require review: costs and event contexts can supply tags, branches
can intentionally export results, and substituting a pronoun can be ambiguous.
"""

import csv
import json
import re
import sys
from collections import Counter, defaultdict
from dataclasses import dataclass

IGNORE = {
    "flattened_default_effects",
    "hints",
    "ability_labels",
    "canonical_text",
    "display_text",
    "oracle_text",
    "trigger_definition",
    "source_text",
}
WRITERS = {
    "ChooseObjects",
    "LookAtTopCards",
    "LookAtObjects",
    "RevealTopCards",
    "SearchLibrary",
    "ChoosePlayer",
    "ChooseCards",
    "ChoosePermanents",
    "RevealTop",
    "Discard",
    "ChooseCardName",
}
READERS = {
    "ForEachTagged",
    "GrantPlayTagged",
    "RevealTagged",
    "CastTagged",
    "PutTaggedRemainderOnLibraryBottom",
    "PutTaggedRemainderOnLibraryTop",
    "ShuffleTaggedIntoLibrary",
    "ExileTagged",
    "ReturnTaggedToHand",
    "ForEachTaggedPlayer",
    "GrantTaggedSpellFreeCastUntilEndOfTurn",
}
READ_FIELDS = {
    "Tagged",
    "TaggedPlayer",
    "target_tag",
    "keep_tagged",
    "source_tag",
    "object_tag",
    "watched_tag",
    "reference_tag",
}
SCOPES = {
    "If": "condition",
    "Conditional": "condition",
    "Unless": "condition",
    "May": "optional",
    "ChooseMode": "mode",
    "ForPlayers": "players",
}
GENERATED = re.compile(r"(?:_\d+$|^__sentence_helper_)")
RIDER = re.compile(
    r"\. (?:It |That (?:creature|card|permanent|player) |They |"
    r"(?:Untap|Tap|Exile|Destroy|Return|Sacrifice) (?:it|that |them))",
    re.I,
)


def boundary(kind):
    if kind.startswith(("ScheduleDelayed", "Reflexive", "Delayed")):
        return "delay"
    if kind.startswith("ForEach"):
        return "loop"
    return SCOPES.get(kind)


def is_effect(x):
    return (
        isinstance(x, dict)
        and isinstance(x.get("kind"), str)
        and (x["kind"].endswith("Effect") or x["kind"] == "ForEachObject")
        and "payload" in x
    )


def children(obj):
    if isinstance(obj, dict):
        for k, v in obj.items():
            if k not in IGNORE and isinstance(v, (list, dict)):
                yield k, v
    elif isinstance(obj, list):
        yield from enumerate(obj)


def roots(obj, path=""):
    # Each resolution program has its own namespace; segments share it.
    if isinstance(obj, dict) and isinstance(obj.get("segments"), list):
        yield path, obj["segments"]
    elif isinstance(obj, list) and any(is_effect(v) for v in obj):
        yield path, obj
    elif is_effect(obj):
        yield path, obj
    else:
        for k, v in children(obj):
            yield from roots(v, f"{path}/{k}")


def facts(obj, kind, top=True):
    if is_effect(obj):
        return
    if isinstance(obj, dict):
        for k, v in obj.items():
            if k in ("moved_tags", "accumulated_tags") and isinstance(v, list):
                for tag in v:
                    if isinstance(tag, str):
                        yield "write", tag
            if (
                k in ("TaggedObjectMatches", "TaggedMatches")
                and isinstance(v, list)
                and v
                and isinstance(v[0], str)
            ):
                yield "read", v[0]
            if not isinstance(v, str):
                continue
            if (
                k in READ_FIELDS
                or (k == "tag" and obj.get("relation") == "IsTaggedObject")
                or (k == "tag" and top and kind in READERS)
            ):
                yield "read", v
            elif top and (
                k in ("all_tag", "match_tag")
                or (k == "tag" and (kind.startswith("Tag") or kind in WRITERS))
            ):
                yield "write", v
            elif v in (
                "IteratedPlayer",
                "IteratedObject",
                "Iterated",
                "Source",
                "TargetPlayer",
            ):
                if not (k == "target" and obj.get("target_spec") is not None):
                    yield "role", v
        for hint in obj.get("hints") or []:
            if isinstance(hint, dict) and obj.get("spec") == "Source":
                surface = hint.get("SourceReference")
                if isinstance(surface, dict) and "ThisPermanentType" in surface:
                    yield "source", surface["ThisPermanentType"]
        if "Target" in obj:
            yield "role", "Target"
    for _, v in children(obj):
        yield from facts(v, kind, False)


@dataclass
class Event:
    kind: str
    path: str
    scope: tuple
    reads: tuple
    writes: tuple
    roles: tuple
    hints: tuple
    operands: tuple = ()


def walk(obj, path, scope=()):
    if not is_effect(obj):
        for k, v in children(obj):
            if k == "self_replacements" and isinstance(v, list):
                for i, branch in enumerate(v):
                    yield from walk(
                        branch,
                        f"{path}/{k}/{i}",
                        scope + (("alternative", path, str(i)),),
                    )
                continue
            yield from walk(v, f"{path}/{k}", scope)
        return
    kind = obj["kind"].removesuffix("Effect")
    payload = obj["payload"]
    # The payment executor runs leading declarations before it resolves the payer.
    if kind == "UnlessPays" and isinstance(payload, dict):
        body = list(payload.get("effects", []))
        while body and is_effect(body[0]):
            first = body[0]
            child = (
                first["payload"].get("effect", first)
                if first["kind"] == "TaggedEffect"
                else first
            )
            if child.get("kind") != "TargetOnlyEffect":
                break
            yield from walk(body.pop(0), path + "/declaration", scope)
        payload = dict(payload, effects=body)
    info = defaultdict(list)
    for key, value in facts(payload, kind):
        info[key].append(value)
    reads, writes, roles, hints = (
        tuple(dict.fromkeys(info[k])) if k in ("source", "write") else tuple(info[k])
        for k in ("read", "write", "role", "source")
    )
    label = f"{path}:{kind}"
    if kind == "Fight" and isinstance(payload, dict):

        def operand(value):
            while isinstance(value, dict) and "SurfaceHinted" in value:
                value = value["SurfaceHinted"]["spec"]
            return value

        a, b = (operand(payload.get(field)) for field in ("creature1", "creature2"))
        if a == b and (
            a == "Source"
            or isinstance(a, dict)
            and "Tagged" in a
            and a["Tagged"] != "__chosen_objects__"
        ):
            hints += ("identical fight operands",)
    if reads or roles or hints or boundary(kind):
        # Track which operand consumes each reference (not just the set).
        # A fight or damage instruction can swap subjects and recipients.
        operands = []
        if isinstance(payload, dict):
            for field in (
                "creature1",
                "creature2",
                "target",
                "target_spec",
                "source",
                "amount",
                "player",
                "controller",
                "spec",
                "counters",
            ):
                if field not in payload or (
                    field == "target" and payload.get("target_spec") is not None
                ):
                    continue
                v = payload[field]
                if isinstance(v, str) and v in (
                    "Source",
                    "IteratedPlayer",
                    "Iterated",
                    "TargetPlayer",
                ):
                    operands.append((field, "role", v))
                else:
                    for tag, value in facts(v, kind, False):
                        if tag in ("read", "role"):
                            operands.append((field, tag, value))
        yield Event(kind, label, scope, reads, (), roles, hints, tuple(operands))
    for k, v in children(payload):
        sub = scope
        if kind == "If" and payload.get("per_player_result"):
            sub += (("players", label, str(k)),)
        elif edge := boundary(kind):
            sub += ((edge, label, str(k)),)
        if k in ("modes", "self_replacements") and isinstance(v, list):
            for i, branch in enumerate(v):
                yield from walk(
                    branch, f"{label}/{k}/{i}", sub + (("alternative", label, str(i)),)
                )
        else:
            yield from walk(v, f"{label}/{k}", sub)
    # Tags capture the result of the wrapped instruction, not its input.
    if writes:
        yield Event(kind, label, scope, (), writes, (), ())


def signature(events):
    # Alpha-rename generated keys by producer position and ignore display hints.
    ids = {}
    out = []
    n = 0
    for e in events:
        if e.reads or e.roles:
            out.append(
                (
                    e.kind,
                    tuple((t, k) for t, _, k in e.scope),
                    tuple(ids.get(r, r) for r in e.reads),
                    e.roles,
                    tuple(
                        (field, ids.get(value, value) if typ == "read" else value)
                        for field, typ, value in e.operands
                    ),
                )
            )
        for tag in e.writes:
            ids[tag] = f"{e.kind}#{n}"
            n += 1
    return out


def inspect(events, text, bound, emit, external=()):
    producers = defaultdict(list)
    seen = {}
    closed = defaultdict(set)
    # This also catches a broken pair where the inner target fell back to
    # Source, so the escaped instruction no longer shares a tag with it.
    pending = {}
    delayed_return = {}
    return_rider = re.search(
        r"return [^.]*to the battlefield[^.]*at the beginning of [^.]*\. (?:It gains |Untap it\.)",
        text,
        re.I,
    )
    control_rider = re.search(
        r"gain control of [^.]+\. (?:Untap (?:it|that creature)\.|It gains )",
        text,
        re.I,
    )
    rider = RIDER.search(text)
    for i, e in enumerate(events):
        for key in e.writes:
            producers[key].append(i)
    for i, e in enumerate(events):
        for key in e.reads:
            if (
                key in external
                or "_cost_" in key
                or key
                in {
                    "__granting_source__",
                    "__provoked_creature",
                    "encore_tokens",
                    "__attacking_group__",
                }
            ):
                continue
            candidates = producers.get(key, ())
            if key not in bound:
                emit("reference", "unbound", e.path, key)
            if not candidates and GENERATED.search(key):
                emit("reference", "no local producer", e.path, key)
            elif (
                candidates
                and candidates[0] > i
                and GENERATED.search(key)
                and e.kind != "LocalRewrite"
            ):
                emit("reference", "read before write", e.path, key)
            elif key in seen:
                prev = seen[key]
                # A branch can refresh a target declared before it. The outer
                # declaration remains available if the branch never ran.
                if any(
                    j < i and e.scope[: len(events[j].scope)] == events[j].scope
                    for j in candidates
                ):
                    continue
                if e.scope[: len(prev.scope)] != prev.scope:
                    edge = next(
                        t
                        for j, t in enumerate(prev.scope)
                        if e.scope[j : j + 1] != (t,)
                    )
                    # May naturally feeds "if you do"; a player loop can export
                    # aggregate sets ("those creatures"). Keep singular leaks.
                    if (
                        edge[0] in ("optional", "mode", "alternative")
                        or key == "__copied_stack_object__"
                    ):
                        continue
                    if edge[0] in ("players", "loop") and (
                        any(t == edge[0] for t, _, _ in e.scope)
                        or re.search(
                            r"\b(those|these|they|them|chosen (?:permanents|cards)|each creature that)\b",
                            text,
                            re.I,
                        )
                    ):
                        continue
                    emit(
                        "timing",
                        "escaped " + edge[0],
                        e.path,
                        f"{key} from {prev.path}",
                    )
        for key in e.writes:
            if (
                key in seen
                and seen[key].scope == e.scope
                and GENERATED.search(key)
                and not (
                    e.kind == "ChooseObjects" and seen[key].kind == "ChooseObjects"
                )
                and "aggregate" not in key
                and "/self_replacements/" not in e.path
                and any(key in later.reads for later in events[i + 1 :])
                and not (seen[key].kind == "ChooseObjects" and e.kind == "Tagged")
            ):
                emit(
                    "reference",
                    "overwritten",
                    e.path,
                    f"{key} previously {seen[key].path}",
                )
            seen[key] = e
        for noun in e.hints:
            if (
                noun == "it"
                and e.kind == "Fight"
                and "identical fight operands" in e.hints
            ):
                continue
            if noun == "identical fight operands":
                emit("reference", "same fighter", e.path, noun)
            elif noun.startswith("that ") or (
                noun == "it"
                and ":ExecuteWithSource/" not in e.path
                and any(t == "delay" for t, _, _ in e.scope)
            ):
                emit("reference", "source fallback", e.path, noun)
        if (
            "IteratedPlayer" in e.roles
            and not any(t in ("loop", "players") for t, _, _ in e.scope)
            and any(x.kind == "ForPlayers" for x in events[:i])
        ):
            emit("timing", "player outside loop", e.path, "IteratedPlayer")
        # A later sibling can use an outer tag legally, yet be a continuation
        # of a nested instruction (the early untap in The Wrath of Khan).
        if return_rider:
            # The returned object has a new identity. A sibling grant may
            # still refer to the pre-return tag instead of the arrival.
            for j, (edge, parent, _) in enumerate(e.scope):
                if edge == "delay" and e.kind in (
                    "MoveToZone",
                    "ReturnToBattlefield",
                    "PutOntoBattlefield",
                ):
                    # A rider can escape both the delay and an enclosing "if".
                    for depth in range(j + 1):
                        delayed_return[e.scope[:depth]] = parent
            if (
                e.scope in delayed_return
                and e.kind in ("ApplyContinuous", "Untap")
                and (e.reads or "Source" in e.roles)
            ):
                emit(
                    "timing",
                    "return continuation outside delay",
                    e.path,
                    delayed_return[e.scope],
                )
        if control_rider:
            for j, (edge, parent, _) in enumerate(e.scope):
                if (
                    edge in ("delay", "condition", "players", "loop")
                    and e.kind == "ApplyContinuous"
                ):
                    pending[e.scope[:j]] = (edge, parent)
            if (
                e.scope in pending
                and e.kind in ("Untap", "ApplyContinuous")
                and e.reads
            ):
                edge, parent = pending[e.scope]
                if not e.path.startswith(parent + "/"):
                    emit(
                        "timing", "control continuation outside " + edge, e.path, parent
                    )
        if rider:
            for key in e.reads:
                for edge, parent in closed.get((e.scope, key), ()):
                    if (
                        not e.path.startswith(parent + "/")
                        and "Remainder" not in e.kind
                        and e.kind
                        not in ("ForEachTagged", "If", "Conditional", "UnlessPays")
                    ):
                        emit(
                            "timing",
                            "shared object after " + edge,
                            e.path,
                            f"{key} also used in {parent}",
                        )
            for j, (edge, parent, _) in enumerate(e.scope):
                if edge in ("delay", "players", "loop", "condition"):
                    for key in e.reads:
                        closed[e.scope[:j], key].add((edge, parent))


def analyze(row, counts):
    base = row["base"]
    counts["inputs"] += 1
    if "error" in base:
        counts["failed"] += 1
        return {("compile", "base failed", "", base["error"][:500])}
    result = set()

    def emit(*args):
        result.add(args)

    if "initial_error" in base:
        emit("compile", "oracle-only retry", "", base["initial_error"][:350])
    for key in set(base["keys"]) - set(base["bound"]):
        if "_cost_" in key or key in ("__granting_source__", "encore_tokens"):
            continue
        emit("reference", "unbound symbol", "", key)
    programs = {k: list(walk(v, k)) for k, v in roots(base["def"])}
    counts["programs"] += len(programs)
    cost_tags = {
        key
        for path, evs in programs.items()
        if "cost" in path
        for e in evs
        for key in e.writes
    }
    for path, events in programs.items():
        if "cost" not in path:
            inspect(
                events,
                row["text"],
                set(base["bound"]),
                emit,
                cost_tags if path == "/spell_effect" else (),
            )
    # A spell or ability whose trigger explicitly says "another" cannot
    # normally use the source for a direct action on that other object.
    for path, events in programs.items():
        if not path.endswith("/Triggered/effects"):
            continue
        obj = base["def"]
        for key in path.strip("/").split("/")[:-1]:
            obj = obj[int(key)] if isinstance(obj, list) else obj[key]
        trigger = obj.get("trigger")
        event = trigger.get("kind", {}) if isinstance(trigger, dict) else {}
        if not isinstance(event, dict) or not any(
            isinstance(v, dict)
            and isinstance(v.get("filter"), dict)
            and v["filter"].get("other")
            for v in event.values()
        ):
            continue
        for e in events:
            if (
                "it" in e.hints
                and ":ExecuteWithSource/" not in e.path
                and e.kind
                in (
                    "Exile",
                    "Destroy",
                    "ReturnToHand",
                    "MoveToZone",
                    "Tap",
                    "Untap",
                    "Counter",
                    "CopySpell",
                )
            ):
                emit("reference", "other object became source", e.path, "it -> Source")
    if row["variants"]:
        counts["probed"] += 1
    for probe in row["variants"]:
        counts["variants"] += 1
        # Preserve coverage counts but exclude substitutions that produce
        # "it or ability", "it card" or change a modifier rather than a noun.
        _, _, suffix = row["text"].partition(probe["from"])
        if probe["to"] == "it" and re.match(
            r" (?:or |card\b|spell\b|token\b|permanent\b|type\b|named\b)", suffix
        ):
            counts["excluded compound"] += 1
            continue
        change = f"{probe['from']!r} -> {probe['to']!r}"
        other = probe["result"]
        if "error" in other:
            counts["rejected probes"] += 1
            emit("differential", "variant failed", change, other["error"][:300])
            continue
        counts["compared"] += 1
        alt = {k: list(walk(v, k)) for k, v in roots(other["def"])}
        if any(
            signature(programs.get(k, [])) != signature(alt.get(k, []))
            for k in programs.keys() | alt.keys()
        ):
            counts["changed variants"] += 1
        for k in programs.keys() | alt.keys():
            a, b = signature(programs.get(k, [])), signature(alt.get(k, []))
            if a != b:
                n = next(
                    (i for i, pair in enumerate(zip(a, b)) if pair[0] != pair[1]),
                    min(len(a), len(b)),
                )
                emit(
                    "differential",
                    "binding changed",
                    k,
                    f"{change} at {n}: {a[n:n+1]} vs {b[n:n+1]}",
                )
    return result


def main(paths):
    writer = csv.writer(sys.stdout)
    writer.writerow(["card", "check", "finding", "location", "evidence", "oracle"])
    if not paths:
        raise SystemExit("Supply at least one export JSONL file")
    for filename in paths:
        counts = Counter()
        names = set()
        with open(filename) as source:
            for line in source:
                row = json.loads(line)
                if row["name"] in names:
                    raise ValueError(f"duplicate card: {row['name']}")
                names.add(row["name"])
                findings = analyze(row, counts)
                for check in {x[0] for x in findings}:
                    counts[check + " inputs"] += 1
                for issue in sorted(findings):
                    counts[issue[1]] += 1
                    writer.writerow([row["name"], *issue, row["text"]])
        print(filename, dict(counts), file=sys.stderr)


if __name__ == "__main__":
    main(sys.argv[1:])
