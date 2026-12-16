"""Register and fit equally sized hand models on the teacher-only training fold."""

import argparse, json, hashlib, time
from pathlib import Path
import numpy as np
import torch
from jepa_features import digest
from jepa_frontier import load, check
from jepa_hand_fit import setup, Data, restore, BATCH
from jepa_hand_mixture import Hands, distribution, likelihood
from jepa_worlds import manifest

ARMS = ("pooled", "mixture")
EPOCHS = 6
SEED = 260415
LR = 0.0015
DECAY = 0.015
HERE = Path(__file__).resolve().parent


def register(a):
    old, report = setup(a)
    base = load(old / "result.json")
    files = [
        "hand-data/result.json",
        "boundaries/settings.json",
        *[
            "hand-study/" + k
            for k in (
                "settings.json",
                "result.json",
                "history.pt",
                "scores.npz",
                "audit.json",
            )
        ],
    ]
    h = {k: digest(a / k) for k in files}
    check(
        h["hand-study/settings.json"] == base["settings"]
        and h["hand-study/history.pt"] == base["models"]["history"]
        and h["hand-study/scores.npz"] == base["evidence"]
        and load(old / "audit.json")["source"] == h["hand-study/result.json"],
        "hand baseline changed",
    )
    out = a / "hand-mixture"
    manifest(
        out,
        dict(
            inputs=h,
            code={
                k: digest(HERE / k)
                for k in (
                    "jepa_hand_mixture.py",
                    "jepa_hand_mixture_fit.py",
                    "test_jepa_hand_mixture.py",
                )
            },
            arms=list(ARMS),
            epochs=EPOCHS,
            seed=SEED,
            lr=LR,
            decay=DECAY,
            batch=BATCH,
            primary="Mean exact log probability of observed unordered hands, mixture minus pooled on fold 2. Paired 12000-draw percentile bootstrap of unordered matchups. Report both vs frozen history. No model selection.",
            split="Teacher-only hand history fit fold 0. Check fold 2, no overlapping lists, both seats of all formats. Exclude mixed pairs. One through nine unknown slots. Reused diagnostic.",
            control="Both warm-start from the same GRU, use identical heads, initialization and batch order. The mixture selects one component per whole hand. Pooled uses the same first-draw law at fixed parameters and keeps a single rate vector for later draws.",
            evaluation="Freeze the two final checkpoints before computing check scores. Use the subset recurrence with multiplicity. Also collapse the fitted mixture at inference to isolate joint dependence. This is not a match evaluation.",
        ),
    )
    return out, report


def build(a):
    old = a / "hand-study"
    torch.manual_seed(SEED)
    net = Hands(restore(old / "history.pt", "history", digest(old / "settings.json")))
    return net


def batch(net, d, ids, arm):
    idx, g, slots = d.batch(ids)
    copies = d.copies[idx]
    r, p = net(d.x, d.links[idx + 1], copies, g, len(ids))
    w, logp = distribution(r, p, copies, g, arm)
    return w, logp, g, slots, copies - d.hidden[idx]


def fit(a, d, out, arm):
    net = build(a)
    opt = torch.optim.AdamW(net.parameters(), lr=LR, weight_decay=DECAY)
    rand = np.random.default_rng(SEED)
    init = hashlib.sha256()
    for v in net.state_dict().values():
        init.update(v.numpy().tobytes())
    order = hashlib.sha256()
    losses = []
    for epoch in range(EPOCHS):
        ids = rand.permutation(d.ids[0])
        order.update(ids.tobytes())
        loss_sum = 0.0
        for start in range(0, len(ids), BATCH):
            take = ids[start : start + BATCH]
            opt.zero_grad(set_to_none=True)
            loss = -likelihood(*batch(net, d, take, arm)).mean()
            loss.backward()
            torch.nn.utils.clip_grad_norm_(
                net.parameters(), 2.0, error_if_nonfinite=True
            )
            opt.step()
            loss_sum += loss.item() * len(take)
        losses.append(loss_sum / len(ids))
        check(np.isfinite(losses[-1]), "invalid fit")
        print(
            arm,
            epoch + 1,
            round(losses[-1], 6),
            round(time.process_time(), 2),
            flush=True,
        )
    tmp = out / (arm + ".tmp")
    torch.save(
        dict(
            model=arm,
            init=init.hexdigest(),
            order=order.hexdigest(),
            loss=losses,
            plan=digest(out / "settings.json"),
            parameters=net.state_dict(),
        ),
        tmp,
    )
    tmp.replace(out / (arm + ".pt"))


def frozen(a, out, arm):
    obj = torch.load(out / (arm + ".pt"), weights_only=True, map_location="cpu")
    check(
        obj["plan"] == digest(out / "settings.json")
        and obj["model"] == arm
        and len(obj["loss"]) == EPOCHS,
        "stale checkpoint",
    )
    net = build(a)
    net.load_state_dict(obj.pop("parameters"))
    check(all(torch.isfinite(x).all() for x in net.parameters()), "nonfinite weights")
    return net.requires_grad_(False).eval(), obj


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("root", type=Path)
    parser.add_argument("--register-only", action="store_true")
    arg = parser.parse_args()
    a = arg.root
    torch.set_num_threads(1)
    out, report = register(a)
    if arg.register_only:
        return
    d = Data(a, report)
    check(len(d.ids[0]) == 39062 and len(d.ids[2]) == 7318, "coverage")
    log = {}
    for arm in ARMS:
        if not (out / (arm + ".pt")).exists():
            check(not (out / "freeze/settings.json").exists(), "missing frozen file")
            fit(a, d, out, arm)
        model, log[arm] = frozen(a, out, arm)
    check(
        all(len({obj[k] for obj in log.values()}) == 1 for k in ("init", "order")),
        "unpaired fit",
    )
    manifest(
        out / "freeze",
        dict(
            settings=digest(out / "settings.json"),
            models={k: digest(out / (k + ".pt")) for k in ARMS},
            parameters=sum(t.numel() for t in model.parameters()),
            training=log,
        ),
    )
    print("frozen", digest(out / "freeze/settings.json"), flush=True)


if __name__ == "__main__":
    main()
