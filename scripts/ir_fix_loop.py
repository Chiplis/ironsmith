#!/usr/bin/env python3
"""Decode, check in the engine, ask for a fix, keep the fix only if the engine likes it better.

  first --tasks T.json --text DIR --ir DIR --out O --corpus C [--truth truth.json]
      First answers: the model's rewrite compiled by the parser, else the model's IR. Each is
      loaded in the engine. Writes O/first.json and O/fix_tasks.json (card, the answer's IR and
      the engine's rendering or error) for `ir_pretrained_model.py predict --task fix`.
  merge --tasks T.json --out O --fix DIR --corpus C [--truth truth.json]
      Loads the fixes and keeps one only when it loads and reads more like the card than the
      first answer did (or the first answer did not load). Writes O/final/<id>.json.

Cards must be in the corpus (their header is taken from it); `--truth` adds a score.
"""
import argparse
import collections
import json
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ir_local_model as M  # noqa: E402
import ir_loo_eval as E  # noqa: E402
import ir_loo_lines as L  # noqa: E402
import ir_neural_model as N  # noqa: E402


def compile_texts(rows):
    if not rows:
        return {}
    out = subprocess.run([E.PROBE, "compile-batch"], input="\n".join(json.dumps(r) for r in rows) + "\n",
                         capture_output=True, text=True, cwd=E.REPO, timeout=7200)
    return {json.loads(l)["id"]: json.loads(l) for l in out.stdout.splitlines() if l.startswith("{")}


def engine(corpus, tasks, answers):
    """{id: IR} -> {id: {loads, text, audit, sim, error, norm}}"""
    batch = [{"id": t["id"], "ir": L.inflate_pred(corpus, t["name"], answers[t["id"]])} for t in tasks if t["id"] in answers]
    res = {}
    for at in range(0, len(batch), 2000):
        res.update(E.load_batch(batch[at:at + 2000]))
    out = {}
    for t in tasks:
        r = res.get(t["id"])
        if r is None:
            continue
        ok = r.get("stage") == "ok"
        out[t["id"]] = {
            "loads": ok, "audit": r.get("audit", ""), "error": "" if ok else f"{r.get('stage', '?')} {r.get('error', '')[:300]}",
            "sim": N.render_similarity(t["card"], t["name"], r["text"]) if ok else 0.0,
            "norm": json.dumps(E.normalize(E.compact(r["ir"], corpus.tri)), sort_keys=True) if ok else None}
    return out


def report(label, corpus, tasks, answers, checked, truth):
    if truth is None:
        print(f"{label}: answered {len(answers)}, load {sum(c['loads'] for c in checked.values())}")
        return
    gold = engine(corpus, tasks, {t["id"]: truth[t["id"]] for t in tasks})
    exact = same = 0
    for t in tasks:
        c, g = checked.get(t["id"]), gold.get(t["id"])
        if c and g and c["loads"] and g["loads"]:
            exact += c["norm"] == g["norm"]
            same += c["audit"] == g["audit"]
    print(f"{label}: answered {len(answers)}, load {sum(c['loads'] for c in checked.values())}, "
          f"exact {exact} ({exact / len(tasks):.1%}), same engine text {same} ({same / len(tasks):.1%})")


def first(args):
    corpus = L.Corpus(args.corpus)
    tasks = json.load(open(args.tasks))
    rows = []
    for t in tasks:
        p = os.path.join(args.text, "pred", t["id"] + ".json") if args.text else ""
        if p and os.path.exists(p):
            lines = json.load(open(p)).get("rewrite")
            if isinstance(lines, list) and all(isinstance(x, str) for x in lines):
                rows.append({"id": t["id"], "name": t["name"],
                             "text": "\n".join([l for l in t["card"].split("\n") if M.META.match(l)] + lines)})
    compiled = compile_texts(rows)
    answers, route = {}, {}
    for t in tasks:
        i = t["id"]
        if "ir" in compiled.get(i, {}):
            answers[i], route[i] = M.canonical(E.compact(compiled[i]["ir"], corpus.tri)), "rewrite"
        elif args.ir and os.path.exists(os.path.join(args.ir, "pred", i + ".json")):
            answers[i], route[i] = json.load(open(os.path.join(args.ir, "pred", i + ".json"))), "ir"
    checked = engine(corpus, tasks, answers)
    os.makedirs(args.out, exist_ok=True)
    json.dump({i: {"ir": answers[i], "route": route[i], **{k: v for k, v in checked.get(i, {}).items() if k != "norm"}}
               for i in answers}, open(os.path.join(args.out, "first.json"), "w"))
    fix = []
    for t in tasks:
        c = checked.get(t["id"])
        if c is None or (c["loads"] and c["sim"] >= args.trust):
            continue  # nothing to show the model, or the answer already reads like the card
        fix.append({"id": t["id"], "name": t["name"], "card": t["card"], "attempt_ir": answers[t["id"]],
                    "result": c["audit"] if c["loads"] else "error: " + c["error"]})
    json.dump(fix, open(os.path.join(args.out, "fix_tasks.json"), "w"))
    print("routes:", dict(collections.Counter(route.values())), "| sent for a fix:", len(fix))
    report("first answers", corpus, tasks, answers, checked, json.load(open(args.truth)) if args.truth else None)


def merge(args):
    corpus = L.Corpus(args.corpus)
    tasks = json.load(open(args.tasks))
    first_answers = json.load(open(os.path.join(args.out, "first.json")))
    fixes = {}
    for t in tasks:
        p = os.path.join(args.fix, "pred", t["id"] + ".json")
        if os.path.exists(p):
            fixes[t["id"]] = json.load(open(p))
    checked = engine(corpus, tasks, fixes)
    final, kept = {}, collections.Counter()
    for t in tasks:
        i = t["id"]
        a, f = first_answers.get(i), checked.get(i)
        if f and f["loads"] and (a is None or not a.get("loads") or f["sim"] > a.get("sim", 0.0) + args.margin):
            final[i] = fixes[i]
            kept["fix kept"] += 1
        elif a is not None:
            final[i] = a["ir"]
            kept["first answer kept" if i in fixes else "no fix asked"] += 1
    os.makedirs(os.path.join(args.out, "final"), exist_ok=True)
    for i, ir in final.items():
        json.dump(ir, open(os.path.join(args.out, "final", i + ".json"), "w"))
    print(dict(kept))
    truth = json.load(open(args.truth)) if args.truth else None
    report("first answers", corpus, tasks, {i: a["ir"] for i, a in first_answers.items()},
           engine(corpus, tasks, {i: a["ir"] for i, a in first_answers.items()}), truth)
    report("every fix applied (no gate)", corpus, tasks, {**{i: a["ir"] for i, a in first_answers.items()}, **fixes},
           engine(corpus, tasks, {**{i: a["ir"] for i, a in first_answers.items()}, **fixes}), truth)
    report("after the gated fix loop", corpus, tasks, final, engine(corpus, tasks, final), truth)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("mode", choices=["first", "merge"])
    ap.add_argument("--tasks", required=True)
    ap.add_argument("--corpus", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--text", help="first: directory of rewrite-task predictions")
    ap.add_argument("--ir", help="first: directory of IR-task predictions")
    ap.add_argument("--fix", help="merge: directory of fix-task predictions")
    ap.add_argument("--truth")
    ap.add_argument("--trust", type=float, default=0.98, help="first: rendering similarity above which no fix is asked")
    ap.add_argument("--margin", type=float, default=0.0, help="merge: how much better a fix must read to replace the answer")
    a = ap.parse_args()
    {"first": first, "merge": merge}[a.mode](a)
