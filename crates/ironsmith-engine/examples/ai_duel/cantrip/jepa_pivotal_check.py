"""Held reverse-order prediction check. No game outcomes enter the players."""

import json, sys, time
from pathlib import Path
import numpy as np
import torch
from jepa_card_train import load, inputs
from jepa_pivotal_data import check, read, register, verify, ARMS, windows
from jepa_pivotal_train import parent, matched
from jepa_features import digest
from jepa_worlds import manifest


def stats(y, deal, pred):
    yes = pred >= 0.032
    return dict(
        mse=float(np.mean((pred - y) ** 2)),
        recommended=int(yes.sum()),
        correct=int((y * pred > 0).sum()),
        rescued=int((yes & (y > 0)).sum()),
        lost=int((yes & (y < 0)).sum()),
        net=float(y[yes].sum()),
        rescued_deals=len(np.unique(deal[yes & (y > 0)])),
    )


def evaluate(rows):
    group = rows["group"].astype(int)
    y = rows["target"].astype(float)
    deal = rows["deal"]
    check(
        len(group) > 0
        and group.min() >= 0
        and group.max() < 88
        and np.isin(y, [-1.0, -0.5, 0.0, 0.5, 1.0]).all(),
        "bad test labels",
    )
    draws = np.random.default_rng(94831).integers(88, size=(10000, 88))
    n = np.bincount(group, minlength=88)[draws].sum(1)
    check(n.min() > 0, "empty bootstrap sample")

    def paired(delta):
        d = np.bincount(group, weights=delta, minlength=88)[draws].sum(1) / n
        return dict(
            mean=float(np.mean(delta)),
            interval95=np.quantile(d, [0.025, 0.975]).tolist(),
        )

    estimates = {}
    report = {}
    for arm in ARMS:
        p = rows[arm].astype(float)
        check(
            p.shape == (len(y), 3)
            and np.isfinite(p).all()
            and np.allclose(p.sum(1), 1)
            and p.min() >= 0,
            "bad probability",
        )
        shift = p[:, 2] - p[:, 0]
        old = rows[arm + "_parent"]
        raw = rows[arm + "_q"]
        labels = np.stack(
            [np.maximum(-y, 0.0), 1.0 - abs(y), np.maximum(y, 0.0)], axis=1
        )
        estimates[arm] = shift
        report[arm] = dict(
            pair=stats(y, deal, shift),
            raw=stats(y, deal, raw),
            parent=stats(y, deal, old),
            predicted_change=float(np.mean(1 - p[:, 1])),
            actual_change=float(np.abs(y).mean()),
            log_loss=float(-(labels * np.log(np.maximum(p, 1e-9))).sum(1).mean()),
            versus_q=paired((shift - y) ** 2 - (raw - y) ** 2),
            versus_parent=paired((shift - y) ** 2 - (old - y) ** 2),
        )
    return dict(
        primary=paired((estimates["jepa"] - y) ** 2 - (estimates["control"] - y) ** 2),
        methods=report,
        rows=len(y),
        groups=len(np.unique(group)),
        scheduled=88,
        deals=len(np.unique(deal)),
        rescues=int((y > 0).sum()),
        harms=int((y < 0).sum()),
    )


@torch.inference_mode()
def infer(a, out, cfg, models, manifest_hash):
    # Only process the eleven designated check shards after both checkpoints are frozen.
    result = []
    groups = {s: i for i, j in enumerate(cfg["test"]) for s in j["seeds"]}
    for j, source in enumerate(models["held"]):
        check(digest(a / source["path"]) == source["sha"], "held data changed")
        shard = load(a / source["path"])
        r = shard["examples"]
        r = r[r["base"] != r["action"]]
        check(
            len(r) == source["pairs"] and set(r["deal"]) <= set(groups), "wrong deals"
        )
        for i in range(0, len(r), 64):
            chunk = r[i : i + 64]
            pair = np.column_stack([chunk["action"], chunk["base"]]).astype(np.int64)
            x = inputs(shard, chunk["state"], chunk["seat"])
            check(
                pair.min() >= 0
                and x[-1].numpy()[np.arange(len(chunk))[:, None], pair].all(),
                "illegal option",
            )
            data = dict(
                group=np.array([groups[s] for s in chunk["deal"]]),
                deal=chunk["deal"],
                seat=chunk["seat"],
                turn=chunk["turn"],
                action=pair,
            )
            for k in ARMS:
                dist, direct = models[k].predict(x, torch.from_numpy(pair))
                _, base = models[k + "_parent"].predict(x, torch.from_numpy(pair))
                data.update(
                    {
                        k: dist.numpy(),
                        k + "_q": direct.numpy(),
                        k + "_parent": base.numpy(),
                    }
                )
            result.append(data)
    rows = {key: np.concatenate([r[key] for r in result]) for key in result[0]}
    path = out / "prediction" / "votes.npz"
    if not path.exists():
        temp = path.with_name("votes.tmp.npz")
        np.savez(temp, **rows)
        temp.replace(path)
    with np.load(path, allow_pickle=False) as stored:
        check(
            set(stored.files) == set(rows)
            and all(np.array_equal(rows[k], stored[k]) for k in rows),
            "different votes",
        )
    manifest(
        out / "prediction" / "lock", dict(schedule=manifest_hash, votes=digest(path))
    )
    return rows


def run(a, follow):
    torch.set_num_threads(1)
    out, cfg = register(a)
    p = out / "complete/settings.json"
    check(p.is_file(), "both models must finish before prediction")
    ready = read(p)
    check(ready["plan"] == digest(out / "settings.json"), "different schedule")
    matched({k: ready["arms"][k]["history"] for k in ARMS})
    models = {}
    for k in ARMS:
        m = out / k / "model.pt"
        check(digest(m) == ready["arms"][k]["model"], "changed model")
        saved = torch.load(m, map_location="cpu", weights_only=True)
        check(
            saved["plan"] == ready["plan"]
            and saved["arm"] == k
            and saved["history"] == ready["arms"][k]["history"]
            and len(saved["history"]) == len(windows()),
            "wrong model",
        )
        models[k + "_parent"] = parent(a, k).eval()
        models[k] = parent(a, k).eval()
        models[k].load_state_dict(saved["net"])
    if follow:
        while not all(
            (a / "card-data-0" / f"{j:03}.npz").exists() for j in range(88, 99)
        ):
            time.sleep(45)
    held = [verify(a, 0, j) for j in range(88, 99)]
    models["held"] = held
    pred = out / "prediction"
    manifest(pred, dict(train=digest(p), held=held))
    rows = infer(a, out, cfg, models, digest(pred / "settings.json"))
    target = []
    for source in held:
        path = a / source["path"]
        check(digest(path) == source["sha"], "held source changed")
        with np.load(path, allow_pickle=False) as d:
            r = d["examples"]
            r = r[r["base"] != r["action"]]
            target.append(r["winner"] - r["teacher"])
    rows["target"] = np.concatenate(target)
    result = evaluate(rows)
    manifest(out / "check", dict(lock=digest(pred / "lock/settings.json"), **result))
    print(json.dumps(result, indent=2), flush=True)


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--follow" in sys.argv)
