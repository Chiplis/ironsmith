"""Execute the frozen five-turn policy and verify its evidence against the longer pilot."""

import sys
from pathlib import Path
import torch
from jepa_frontier import check, load
from jepa_features import digest
from jepa_hand_panel import setup, reference
from jepa_hand_player import Memory
from jepa_pool_plan import register
from jepa_pool import search, resolve
from jepa_match import Watch
from jepa_views import Views
from jepa_worlds import Host, MODE, fingerprint, check_root, manifest, read, save
from jepa_resample import FIVE


def selected(cases):
    jobs = []
    for i, c in enumerate(cases):
        q = next((q for q in c["queries"] if q["broad"]), None)
        if q is not None:
            jobs.append((i, q))
    check(len(jobs) >= 3, "too few broad cases")
    return jobs[:3]


def compare(live, old):
    check(
        live["observation"] == old["observation"] and live["choices"] == old["choices"],
        "native decision changed",
    )
    u = live["arms"][FIVE]
    v = old["arms"][FIVE]
    check(
        u["attempts"] == v["attempts"] == len(live["samples"])
        and u["gaps"] == v["gaps"]
        and (u["status"] == "change") == (v["status"] == "change"),
        "different vote",
    )
    for slot, (a, b) in enumerate(zip(live["samples"], old["samples"])):
        check(
            a["salt"] == b["salt"] and a.get("error") == b.get("error"), "changed draw"
        )
        if not "error" in a:
            check(
                a["traces"][FIVE] == b["traces"][FIVE], f"changed path at draw {slot}"
            )


def execute(a, c, q, encoder, weights, prior):
    ref = reference(a, c)
    native = Host("train.json", c["pair"], "115", MODE, actor=a / "actor-extend")
    m = Memory(q["seat"])
    try:
        host = Watch(native, segments=True)
        row = host.ask("start", c["seed"], 2)
        for j in range(q["index"] + 1):
            check_root(ref[j], row)
            if row["actor"] == m.seat:
                m.observe(row)
            if j < q["index"]:
                row = host.ask("play", row["base"])
        check(
            fingerprint(row) == q["obs"]
            and row["base"] == q["choices"][0]
            and row["actor"] == q["seat"],
            "did not reach observation",
        )
        pick, evidence = search(host, encoder, row, q["choices"][1], weights, prior, m)
        return dict(
            pick=pick,
            evidence=evidence,
            obs=q["obs"],
            id=q["id"],
            prompts=q["index"] + 1,
        )
    finally:
        native.close()


def run(a):
    torch.set_num_threads(1)
    check((a / "pool/settings.json").exists(), "register first")
    cases = register(a)
    _, original, weights, prior = setup(a)
    check(cases == original, "different sample")
    out = a / "pool/replay"
    encoder = Views(a)
    jobs = selected(cases)
    manifest(
        out,
        dict(
            plan=digest(a / "pool/settings.json"),
            program=digest(__file__),
            selected=[[i, q["id"]] for i, q in jobs],
        ),
    )
    result = {}
    for i, q in jobs:
        name = f"{i:03}.json.gz"
        p = out / name
        if not p.exists():
            save(p, execute(a, cases[i], q, encoder, weights, prior))
        r = read(p)
        e = r["evidence"]
        check(
            r["id"] == q["id"]
            and r["obs"] == q["obs"]
            and r["prompts"] == q["index"] + 1,
            "stale replay",
        )
        old = []
        for key, folder in [("uniform", "resample"), ("history", "hand-panel")]:
            data = read(a / folder / name)
            item = next(v for v in data["results"] if v["id"] == q["id"])
            if key == "history":
                check(e["prior"] == item["prior"], "wrong prior")
            old.append(item["record"])
            compare(e[key], item["record"])
        orig = resolve(*old)
        check(
            orig == resolve(e["uniform"], e["history"])
            and q["choices"][int(orig["accept"]["pooled"])] == r["pick"],
            "wrong pooled player",
        )
        result[name] = digest(p)
        print(i, r["id"], r["prompts"], e["prior"]["mode"], r["pick"], flush=True)
    manifest(
        out / "checked", dict(files=result, registration=digest(out / "settings.json"))
    )


if __name__ == "__main__":
    run(Path(sys.argv[1]))
