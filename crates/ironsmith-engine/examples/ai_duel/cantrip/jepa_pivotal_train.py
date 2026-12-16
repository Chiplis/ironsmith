"""Continue both Medium backbones over the same ordered counterfactual and teacher data."""

import argparse, math, time, hashlib
from pathlib import Path
import numpy as np
import torch
from jepa_pivotal import Pivotal, joint_loss
from jepa_pivotal_data import check, read, register, stage, ARMS, SEED, BATCH
from jepa_card_train import mix, forward, device_batch, batches, save
from jepa_transformer import ema
from jepa_features import digest
from jepa_scale import RUNS
from jepa_worlds import manifest


def parent(a, arm):
    state = torch.load(
        a / RUNS[arm] / "model.pt", map_location="cpu", weights_only=True
    )
    cfg = state["config"]
    check(cfg == read(a / "scale-38x25/settings.json")["models"][arm], "wrong parent")
    table = np.zeros_like(state["net"]["encoder.net.table"].numpy())
    torch.manual_seed(SEED)
    net = Pivotal(cfg["size"], table, cfg["seed"])
    diff = net.load_state_dict(state["net"], strict=False)
    check(
        not diff.unexpected_keys
        and set(diff.missing_keys) == {"pair." + s for s in net.pair.state_dict()},
        "partial warm start",
    )
    return net


def streams(net, device):
    net.to(device)
    groups = [
        dict(
            params=[p for k, p in net.named_parameters() if not k.startswith("pair.")]
        ),
        dict(params=net.pair.parameters()),
    ]
    return (
        net,
        net.target(),
        torch.optim.AdamW(groups, lr=1e-4, weight_decay=0.035, foreach=False),
    )


def update(net, target, opt, batch, arm):
    scale = float(arm == "jepa")
    opt.zero_grad(set_to_none=True)
    out, z = forward(net, target, batch, scale)
    loss = joint_loss(out, batch, z, scale)
    loss.backward()
    norm = torch.nn.utils.clip_grad_norm_(net.parameters(), 1.5)
    opt.step()
    if scale:
        ema(net.encoder, target)
    return torch.stack([loss.detach(), norm.detach()])


def rate(opt, step, progress):
    factor = min(1.0, (step + 1) / 120) * (0.6 + 0.4 * math.cos(math.pi * progress))
    for g, lr in zip(opt.param_groups, (0.000082, 0.0008), strict=True):
        g["lr"] = lr * factor


def step_window(stream, arm, group, i, nwin, step, device, smoke=False):
    net, target, opt = stream
    net.train()
    rng = np.random.default_rng([SEED, i])
    stats = []
    started = time.monotonic()
    seen = 0
    rows = group["examples"]
    count = (
        len(rows)
        + 5 * int((rows["base"] != rows["action"]).sum())
        + 6 * int((rows["winner"] != rows["teacher"]).sum())
    )
    order = hashlib.sha256()
    for j, b in enumerate(batches(group, BATCH, rng, True, True)):
        for k in ["horizon", "action", "win", "index", "present"]:
            order.update(b[k].numpy().tobytes())
        rate(opt, step, (i + seen / count) / nwin)
        stats.append(update(net, target, opt, device_batch(b, device), arm))
        seen += len(b["win"])
        step += 1
        if j == 0 or step % 100 == 0:
            current = torch.stack(stats).mean(0).tolist()
            check(np.isfinite(current).all(), "nonfinite training")
            print(
                arm,
                i,
                j,
                step,
                seen,
                current,
                round(seen / (time.monotonic() - started), 1),
                flush=True,
            )
        if smoke:
            break
    result = torch.stack(stats)
    check(
        torch.isfinite(result).all().item() and (smoke or count - seen in (0, 1)),
        "invalid training window",
    )
    return dict(
        index=i,
        step=step,
        seen=seen,
        examples=len(rows),
        batch_order=order.hexdigest(),
        loss=result.mean(0).tolist(),
    )


def restore(a, out, plan, arm, device):
    folder = out / arm
    folder.mkdir(exist_ok=True)
    stream = streams(parent(a, arm), device)
    net, target, opt = stream
    weights = sum(p.numel() for p in net.parameters())
    print("Initialized", arm, weights, "trainable parameters", flush=True)
    h = []
    if (folder / "resume.pt").exists():
        state = torch.load(folder / "resume.pt", map_location="cpu", weights_only=True)
        check(state["arm"] == arm and state["plan"] == plan, "different training plan")
        net.load_state_dict(state["model"])
        target.load_state_dict(state["target"])
        opt.load_state_dict(state["optimizer"])
        h = state["history"]
        for i, info in enumerate(h):
            check(
                info["index"] == i
                and digest(out / "windows" / f"{i:02}" / "settings.json")
                == info["data"],
                "wrong window",
            )
    return stream, h


def matched(history):
    u, v = (history[k] for k in ARMS)
    check(abs(len(u) - len(v)) <= 1, "inconsistent training cursor")
    for x, y in zip(u, v):
        check(
            all(
                x[k] == y[k]
                for k in ("index", "step", "seen", "batch_order", "examples", "data")
            ),
            "different model input sequence",
        )


def run(a, device, smoke, follow):
    torch.set_num_threads(1)
    out, cfg = register(a)
    plan = digest(out / "settings.json")
    if smoke:
        group = mix(stage(a, out, 0, False))
        for arm in ARMS:
            stream = streams(parent(a, arm), device)
            print(
                step_window(
                    stream, arm, group, 0, len(cfg["windows"]), 0, device, True
                ),
                flush=True,
            )
            del stream
        return
    models, h = {}, {}
    for k in ARMS:
        models[k], h[k] = restore(a, out, plan, k, device)
    matched(h)
    total = len(cfg["windows"])
    if not any(h.values()):
        for x, y in zip(
            models["jepa"][0].pair.parameters(),
            models["control"][0].pair.parameters(),
            strict=True,
        ):
            check(torch.equal(x, y), "different pair initialization")
    for i in range(min(map(len, h.values())), total):
        paths = stage(a, out, i, follow)
        group = mix(paths)
        sha = digest(out / "windows" / f"{i:02}" / "settings.json")
        for k in ARMS:
            if len(h[k]) > i:
                check(h[k][i]["data"] == sha, "resume data changed")
                continue
            step = h[k][-1]["step"] if h[k] else 0
            stats = step_window(models[k], k, group, i, total, step, device)
            h[k].append(dict(data=sha, **stats))
            matched(h)
            net, target, opt = models[k]
            save(
                out / k / "resume.pt",
                dict(
                    arm=k,
                    plan=plan,
                    model=net.state_dict(),
                    target=target.state_dict(),
                    optimizer=opt.state_dict(),
                    history=h[k],
                ),
            )
            print("Finished", k, i + 1, total, step, stats["step"], flush=True)
        del group
    result = {}
    for k in ARMS:
        check(len(h[k]) == total, "unfinished")
        p = out / k / "model.pt"
        if not p.exists():
            save(p, dict(arm=k, plan=plan, net=models[k][0].state_dict(), history=h[k]))
        state = torch.load(p, map_location="cpu", weights_only=True)
        check(
            state["plan"] == plan and state["arm"] == k and state["history"] == h[k],
            "invalid final model",
        )
        check(
            all(
                torch.equal(w.cpu(), state["net"][n])
                for n, w in models[k][0].state_dict().items()
            ),
            "changed checkpoint",
        )
        result[k] = dict(model=digest(p), history=h[k])
        del state
    manifest(
        out / "complete",
        dict(
            plan=plan,
            arms=result,
            additional_examples=sum(t["examples"] for t in h[ARMS[0]]),
            additional_visits=sum(t["seen"] for t in h[ARMS[0]]),
        ),
    )
    print("Both training runs complete", flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--register-only", action="store_true")
    p.add_argument("--device", choices=("cpu", "mps", "cuda"), default="cpu")
    p.add_argument("--smoke", action="store_true")
    p.add_argument("--follow", action="store_true")
    args = p.parse_args()
    if args.register_only:
        d, c = register(args.root)
        print(
            digest(d / "settings.json"),
            len(c["windows"]),
            c["train_deals"],
            len(c["test"]),
        )
    else:
        check(
            (args.root / "pivotal/settings.json").exists(), "register before training"
        )
        run(args.root, args.device, args.smoke, args.follow)
