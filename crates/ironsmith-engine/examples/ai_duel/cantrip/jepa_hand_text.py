"""Transfer hand sampling corrections using the frozen public Cantrip text table."""

import argparse, json, time, hashlib
from pathlib import Path
import numpy as np
import torch
from torch.nn import functional as F

from jepa_frontier import check, load
from jepa_features import digest
from jepa_hand_fit import Data, restore, setup
from jepa_hand_sampler import weight, log_specific
from jepa_transformer import text_table
from jepa_worlds import manifest

SEED = 260417
ARMS = ("name", "shuffled", "text")
BATCH = 2048
RIDGE = 60.0
STEPS = 12
HERE = Path(__file__).resolve().parent


def basis(table, arm):
    """Fix the 64-dimensional representation before looking at any hand labels."""
    check(arm in ARMS, "unknown features")
    if arm == "name":
        return None
    x = torch.tensor(table, dtype=torch.float32)
    x = F.normalize(x[1:] - x[1:].mean(0), dim=1)
    if arm == "shuffled":
        x = x[np.random.default_rng(SEED).permutation(len(x))]
    return F.pad(x, (0, 0, 1, 0))


def register(a):
    base, raw = setup(a)
    weights = load(base / "result.json")
    table = text_table()
    check(
        table.shape == (2105, 64) and np.isfinite(table).all(), "card features changed"
    )
    check(
        weights["models"]["history"] == digest(base / "history.pt")
        and weights["evidence"] == digest(base / "scores.npz")
        and load(base / "audit.json")["source"] == digest(base / "result.json"),
        "history model changed",
    )
    out = a / "hand-text"
    deps = [
        "hand-data/result.json",
        "hand-study/result.json",
        "hand-study/audit.json",
        "hand-study/settings.json",
        "hand-study/history.pt",
        "hand-study/scores.npz",
        "boundaries/settings.json",
        "v78/network.py",
        "v78/jepa_transformer.py",
        "v78/jepa_hand_fit.py",
        "v78/jepa_hand_sampler.py",
    ]
    manifest(
        out,
        dict(
            inputs={k: digest(a / k) for k in deps},
            code={
                k: digest(HERE / k)
                for k in ("jepa_hand_text.py", "test_jepa_hand_text.py")
            },
            seed=SEED,
            arms=list(ARMS),
            table=hashlib.sha256(table.tobytes()).hexdigest(),
            checkpoint=digest("v125-64.pt"),
            batch=BATCH,
            ridge=RIDGE,
            steps=STEPS,
            design="Freeze all GRU features and original scores. Add a linear correction conditioned on the public hidden state of each candidate. Train by regularized whole-hand log likelihood on the same fold 0 teacher positions. Use only Cantrip's public immutable text table. Permute nonpadding rows once for the matched control. A separate name table cannot transfer to unseen names.",
            primary="Mean exact log probability of the observed unordered hand on fold 2, text minus shuffled. Bootstrap 36 whole matchups, 12000 draws. Also report contrasts with name and unchanged history. Reused exploratory split.",
            diagnostic="For hands containing a name unseen on fold 0, hide one uniformly chosen physical copy among the unseen names. Score its name conditional on the remaining hand and on the hidden name being unseen. Report all feasible slots with at least two possible names, one per eligible hand. Evaluation only. No refitting or playing-strength claim.",
        ),
    )
    return out, raw, table


@torch.no_grad()
def context(net, x, links):
    state = None
    for idx in links.unbind(1):
        state = net.cell(x[idx], state) * idx.ne(0).unsqueeze(1)
    # Unit-scale card bias and bounded features so long games cannot dominate by scale.
    return net.out(state).flatten(), F.pad(state / (24**0.5), (1, 0), value=1.0)


def prepare(d, net, ids):
    for i in range(0, len(ids), BATCH):
        take = ids[i : i + BATCH]
        idx, g, slots = d.batch(take)
        base, ctx = context(net, d.x, d.links[idx + 1])
        yield (
            base,
            ctx,
            torch.tensor(d.names[idx.numpy()], dtype=torch.long),
            g,
            slots,
            d.copies[idx] - d.hidden[idx],
        )


def logrates(bundle, lookup):
    base, ctx, names, g, slots, other = bundle
    z = base if lookup is None else base + (ctx * lookup[names]).sum(1)
    return weight(z, g, len(slots))


def gather(bundle, rates):
    g, slots, other = bundle[-3:]
    return F.pad(rates, (1, 0))[slots], rates.new_zeros(len(slots)).index_add_(
        0, g, rates * other
    )


def fit(data, features, size):
    theta = torch.zeros(
        size if features is None else features.shape[1], 25, requires_grad=True
    )
    opt = torch.optim.LBFGS(
        [theta],
        lr=1.0,
        max_iter=STEPS,
        max_eval=STEPS * 2,
        history_size=7,
        line_search_fn="strong_wolfe",
    )

    def closure():
        opt.zero_grad(set_to_none=True)
        loss = 0.5 * RIDGE * theta.square().sum()
        total = loss.item()
        loss.backward()
        for bundle in data:
            lookup = theta if features is None else features @ theta
            rates = logrates(bundle, lookup)
            nll = -log_specific(*gather(bundle, rates)).sum()
            total += nll.item()
            nll.backward()
        check(
            np.isfinite(total) and torch.isfinite(theta.grad).all(),
            "invalid likelihood",
        )
        return torch.tensor(total, dtype=torch.double)

    start = float(closure())
    opt.step(closure)
    final = float(closure())
    check(final < start, "correction failed to fit")
    return theta.detach(), dict(
        initial=start,
        final=final,
        steps=opt.state[theta]["n_iter"],
        calls=opt.state[theta]["func_evals"],
    )


def frozen(a):
    folder = a / "hand-study"
    return restore(folder / "history.pt", "history", digest(folder / "settings.json"))


def train(a, register_only=False):
    torch.set_num_threads(1)
    out, raw, table = register(a)
    if register_only:
        return
    plan = digest(out / "settings.json")
    if (out / "freeze/settings.json").exists():
        check(
            load(out / "freeze/settings.json")["plan"] == plan
            and digest(out / "models.pt")
            == load(out / "freeze/settings.json")["models"],
            "changed frozen fit",
        )
        return
    d = Data(a, raw)
    net = frozen(a)
    data = list(prepare(d, net, d.ids[0]))
    cards = torch.unique(torch.cat([b[2] for b in data]))
    check(
        len(cards) == 473 and len(d.ids[0]) == 39062 and int(cards.min()) > 0,
        "training fold",
    )
    print("prepared", len(cards), time.process_time(), flush=True)
    history = {}
    models = {}
    for arm in ARMS:
        features = basis(table, arm)
        models[arm], history[arm] = fit(data, features, len(table))
        print(arm, history[arm], round(time.process_time(), 2), flush=True)
    tmp = out / "models.tmp"
    torch.save(dict(plan=plan, seen=cards, weights=models), tmp)
    tmp.replace(out / "models.pt")
    manifest(
        out / "freeze",
        dict(
            plan=plan,
            models=digest(out / "models.pt"),
            fits=history,
            fit=len(d.ids[0]),
            names=len(cards),
        ),
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    p.add_argument("--register-only", action="store_true")
    args = p.parse_args()
    train(args.root, args.register_only)
