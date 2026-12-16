"""Compare six-step search and the switch screen on shared training draws."""

from collections import Counter
from pathlib import Path
import sys, time
import torch
import numpy as np

from jepa_breadth import options
from jepa_frontier import check, load
from jepa_features import digest
from jepa_match import Watch
from jepa_repeat import decide, direct, verify
from jepa_resample_report import status, interval
from jepa_resample_run import register as original, audit
from jepa_stopping_study import commit
from jepa_views import Views
from jepa_wide_duels import cpu
from jepa_worlds import Host, MODE, check_root, read, save, manifest, fingerprint

HERE = Path(__file__).resolve().parent


def register(a):
    cases, plans = original(a)
    src = a / "verification-policy"
    ref = load(src / "result.json")
    stop = load(a / "stopping/result.json")
    check(
        ref["plan"] == digest(src / "settings.json")
        and ref["weights"] == digest(src / "weights/settings.json")
        and stop["weights"] == digest(a / "stopping/weights/settings.json")
        and load(a / "stopping/audit.json")["study"]
        == digest(a / "stopping/result.json")
        and load(src / "settings.json")["parent"] == digest(a / "stopping/audit.json")
        and len(cases) == 123,
        "wrong models",
    )
    for name, h in load(src / "settings.json")["source"].items():
        check(digest(HERE / name) == h, "different controller " + name)
    saved = load(a / "stopping/weights/settings.json")
    threshold = load(src / "weights/settings.json")["simple"]["cutoff"]
    methods = dict(
        evaluator=saved["evaluator"],
        rule=saved["rules"]["forecasts"],
        controller=plans["controller"],
        threshold=threshold,
    )
    out = a / "repeat-panel"
    manifest(
        out,
        dict(
            stopping=digest(a / "stopping/result.json"),
            parent=digest(a / "resample/settings.json"),
            reference=digest(a / "triage/predictions.npz"),
            study=digest(src / "result.json"),
            code={
                name: digest(HERE / name)
                for name in (
                    "jepa_repeat.py",
                    "jepa_repeat_panel.py",
                    "test_jepa_repeat.py",
                    "jepa_resample_report.py",
                )
            },
            primary="Net rescues using forecast stopping for both votes minus the switch rule with selective verification. Same 201 nonzero interventions from 2388 recorded checks. Cluster bootstrap by all 110 matchup groups. No outcome join until the entire panel is available.",
            secondary="Replace only the second vote by selective depth. Also check the simpler first-vote cutoff with selective verification.",
            protocol="Use the exact matched salt sequence. Prefer saved selective prefixes, extend from fixed five as available. Replay the native v115 teacher up to the same observed menu when missing a draw or horizon. Supplement only from that draw. Reproduce the first available checkpoint independently on the first query. Preserve the original pair order and v115 after each probe.",
            limits="This panel conditions computation on nonzero interventions. No per-arm CPU comparison or estimate of whole-game win rate. The original records are from the same training check split as the model comparisons.",
        ),
    )
    return out, cases, plans, methods


class Supplement:
    def __init__(self, a, case, q, encoder):
        self.a, self.case, self.q, self.encoder = a, case, q, encoder
        self.native = None

    def start(self):
        case, q = self.case, self.q
        p = self.a / "card-games-0" / f'{case["file"]:04}.json.gz'
        check(digest(p) == case["sha"], "different teacher file")
        teacher = read(p)[case["position"]]
        check(
            teacher["seed"] == case["seed"] and teacher["pair"] == case["pair"],
            "wrong initial state",
        )
        self.native = Host(
            "train.json", case["pair"], "115", MODE, actor=self.a / "actor-extend"
        )
        self.host = Watch(self.native, segments=True)
        row = self.host.ask("start", case["seed"], 2)
        for i in range(q["index"] + 1):
            check(
                "x" in row
                and set(row).isdisjoint(
                    {"truth", "end", "winner", "seed", "sampled_opponent"}
                )
                and row.get("node", 0) == 0,
                "invalid view",
            )
            check_root(teacher["rows"][i], row)
            if i != q["index"]:
                row = self.host.ask("play", row["base"])
        choices = q["choices"]
        main, _, _, broad = options(row)
        check(
            q["obs"] == fingerprint(row)
            and row["turn"] == q["turn"]
            and row["actor"] == q["seat"]
            and row["ask"] == q["ask"]
            and row["base"] == choices[0]
            and (choices[1] in main) == q["primary"]
            and (choices[1] in broad) == q["broad"],
            "different prompt",
        )

    def fetch(self, salt):
        if self.native is None:
            self.start()
        return direct(
            self.host,
            self.encoder,
            self.q["turn"],
            self.q["seat"],
            self.q["choices"],
            salt,
        )

    def close(self):
        if self.native is not None:
            self.native.close()


def collect(a, i, case, old, models, encoder, sha, source):
    start = cpu()
    results = []
    for j, (q, base) in enumerate(zip(case["queries"], old["results"], strict=True)):
        supplier = Supplement(a, case, q, encoder)
        try:
            tests = decide(base["record"], models, supplier.fetch, repeat=i == j == 0)
        finally:
            supplier.close()
        results.append(dict(id=q["id"], answer=tests))
    return dict(plan=sha, parent=source, results=results, add_cpu=cpu() - start)


def check_case(case, i, old, row, models, sha, source):
    check(
        row["plan"] == sha and row["parent"] == source and row["add_cpu"] >= 0,
        "changed input",
    )
    for j, (q, base, record) in enumerate(
        zip(case["queries"], old["results"], row["results"], strict=True)
    ):
        check(record["id"] == q["id"] == base["id"], "wrong intervention")
        if i == j == 0:
            check(len(record["answer"]["extra"]) > 0, "missing repeat")
        verify(base["record"], models, record["answer"], repeat=i == j == 0)


def summarize(data, ref):
    y, g, deals = ref["y"], ref["group"], ref["deal"]
    check(
        sorted(data) == np.flatnonzero(y).tolist() and np.isin(y, [-1, 0, 1]).all(),
        "incomplete panel",
    )
    masks = {}
    stats = {}
    for key in ("switch", "both", "selective", "threshold"):
        statuses = np.full(len(y), "unchanged", dtype="<U16")
        for i, (q, base, ans) in data.items():
            check(
                q["seat"] == ref["seat"][i] and q["turn"] == ref["turn"][i],
                "wrong observation",
            )
            if key == "switch":
                statuses[i] = status(key, base["arms"], q["primary"], q["broad"])
            else:
                statuses[i] = ans["methods"][key] if q["broad"] else "excluded"
        take = statuses == "change"
        masks[key] = take
        rescue = (y > 0) & take
        harm = (y < 0) & take
        stats[key] = dict(
            rescues=int(rescue.sum()),
            harms=int(harm.sum()),
            net=int(y[take].sum()),
            rescued_deals=len(np.unique(deals[rescue])),
            harmed_deals=len(np.unique(deals[harm])),
            possible_rescue=dict(Counter(statuses[y > 0].tolist())),
            possible_harm=dict(Counter(statuses[y < 0].tolist())),
        )
    for key, v in stats.items():
        v["vs_switch"] = interval(y * (masks[key].astype(float) - masks["switch"]), g)
    return dict(
        pairs=len(y),
        nonzero=len(data),
        groups=len(np.unique(g)),
        methods=stats,
        both_vs_selective=interval(
            y * (masks["both"].astype(float) - masks["selective"]), g
        ),
    )


def run(a, only, follow):
    torch.set_num_threads(1)
    check(only or (a / "repeat-panel/settings.json").exists(), "register before run")
    out, cases, plans, models = register(a)
    if only:
        return
    sha = digest(out / "settings.json")
    cfg = load(out / "settings.json")
    encoder = Views(a)
    data, files = {}, {}
    extra = 0
    spent = 0.0
    for i, case in enumerate(cases):
        name = f"{i:03}.json.gz"
        source = a / "resample" / name
        while not source.exists():
            if not follow:
                return
            time.sleep(20)
        old = read(source)
        h = digest(source)
        audit(case, old, cfg["parent"], plans)
        dest = out / name
        if not dest.exists():
            raw = collect(a, i, case, old, models, encoder, sha, h)
            check_case(case, i, old, raw, models, sha, h)
            save(dest, raw)
        r = read(dest)
        check_case(case, i, old, r, models, sha, h)
        files[name] = dict(parent=h, result=digest(dest))
        spent += r["add_cpu"]
        for q, base, item in zip(
            case["queries"], old["results"], r["results"], strict=True
        ):
            check(q["id"] not in data, "duplicate decision")
            extra += len(item["answer"]["extra"])
            data[q["id"]] = (q, base["record"], item["answer"])
        print(
            "verified",
            i + 1,
            "decisions",
            len(data),
            "additional draws",
            extra,
            "supplement cpu",
            round(spent, 3),
            flush=True,
        )
    while not (a / "resample/result.json").exists():
        if not follow:
            return
        time.sleep(20)
    parent = load(a / "resample/result.json")
    check(
        parent["plan"] == cfg["parent"]
        and parent["files"] == {k: v["parent"] for k, v in files.items()}
        and cfg["reference"] == digest(a / "triage/predictions.npz"),
        "different reference",
    )
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as ref:
        summary = summarize(data, dict(ref))
    check(
        (summary["pairs"], summary["nonzero"], summary["groups"]) == (2388, 201, 110),
        "missing decisions",
    )
    result = dict(
        plan=sha,
        parent=digest(a / "resample/result.json"),
        files=files,
        additional_draws=extra,
        add_cpu=spent,
        **summary,
    )
    commit(out / "result.json", result)
    print(summary)


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv, "--follow" in sys.argv)
