"""Local scratch PPO. Run at repository root. See SCRATCH.md."""

import argparse
from collections import Counter, defaultdict
from pathlib import Path
import json
import os
import random
import shutil
import subprocess
import time
import zlib

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F
from live_transformer import Server, POOL, PILOT, VALUE, LAB
from duels import schedule, digest

ROOT = Path("target/scratch-selfplay-v1")
SEED = 827236
TRAIN, DEV, TEST = 1200000000, 1500000000, 1800000000
MILESTONES = [
    0,
    1000,
    5000,
    10000,
    20000,
    25000,
    30000,
    40000,
    50000,
    60000,
    70000,
    75000,
    80000,
    90000,
    100000,
]
CONFIG = dict(
    width=64,
    layers=2,
    heads=4,
    lr=0.0003,
    clip=0.2,
    gae=0.98,
    entropy=0.01,
    value=0.5,
    epochs=3,
    minibatch=128,
    target_kl=0.02,
    games=128,
    seed=SEED,
    train=TRAIN,
    dev=DEV,
    test=TEST,
    milestones=MILESTONES,
)


def encode(obs, hist, cards):
    # Local pointers are resolved by gather, never learned as absolute IDs.
    n = 1 + len(obs["cards"]) + len(obs["actions"]) + min(6, len(hist))
    ids = np.zeros((n, 4), np.int64)
    x = np.zeros((n, 64), np.float32)
    ids[0] = [8, 0, 0, 0]
    x[0, :22] = obs["state"]
    phase = zlib.crc32(obs["phase"].encode()) % 256
    for i, (zone, name, f, flags, link) in enumerate(obs["cards"], 1):
        ids[i] = zone, cards.get(name, 1), 0, link
        x[i, 26:48], x[i, 48:62] = f, flags
        x[i, 62] = i / 64
    start = 1 + len(obs["cards"])
    for i, ((a, b), f) in enumerate(obs["actions"], start):
        assert 0 <= a < start and 0 <= b < start and f[19] == 0
        ids[i] = 6, ids[a, 1], a, b
        x[i, :48] = f
        x[i, 20] = 0
    for j, (name, f) in enumerate(reversed(hist[-6:])):
        ids[n - 1 - j] = 7, name, 0, 0
        x[n - 1 - j] = f
        x[n - 1 - j, 63] = (j + 1) / 6
    return ids, x, phase, start, len(obs["actions"])


def pack(rows, device):
    n = (max(len(r[0]) for r in rows) + 7) // 8 * 8
    ids = np.zeros((len(rows), n, 4), np.int64)
    x = np.zeros((len(rows), n, 64), np.float32)
    for i, (t, f, *_) in enumerate(rows):
        ids[i, : len(t)] = t
        x[i, : len(t)] = f
    return [torch.as_tensor(v, device=device) for v in (ids, x, [r[2] for r in rows])]


class Block(nn.Module):
    def __init__(self, d):
        super().__init__()
        self.qkv = nn.Sequential(nn.LayerNorm(d), nn.Linear(d, d * 3))
        self.proj = nn.Linear(d, d)
        self.ff = nn.Sequential(
            nn.LayerNorm(d), nn.Linear(d, 3 * d), nn.GELU(), nn.Linear(3 * d, d)
        )

    def forward(self, x, mask):
        b, n, d = x.shape
        h = CONFIG["heads"]
        q, k, v = self.qkv(x).reshape(b, n, 3, h, d // h).permute(2, 0, 3, 1, 4)
        y = F.scaled_dot_product_attention(q, k, v, attn_mask=mask)
        x = x + self.proj(y.transpose(1, 2).reshape(b, n, d))
        return x + self.ff(x)


class Actor(nn.Module):
    def __init__(self, combat=False):
        super().__init__()
        d = CONFIG["width"]
        self.kind = nn.Embedding(9, d, padding_idx=0)
        self.name = nn.Embedding(256, d, padding_idx=0)
        self.phase = nn.Embedding(256, d)
        self.features = nn.Linear(64, d)
        self.links = nn.Linear(2 * d, d, bias=False)
        self.blocks = nn.ModuleList(Block(d) for _ in range(CONFIG["layers"]))
        self.norm = nn.LayerNorm(d)
        self.policy = nn.Linear(d, 1)
        self.value = nn.Linear(d, 1)
        self.combat = None
        if combat:
            from scratch_combat import Combat

            self.combat = Combat()
        with torch.no_grad():
            self.name.weight.mul_(0.12)
            self.kind.weight.mul_(0.15)
            self.phase.weight.mul_(0.1)
            self.policy.weight.mul_(0.1)
            self.value.weight.mul_(0.1)

    def forward(self, ids, x, phase):
        kind, name, a, b = ids.unbind(-1)
        z = self.kind(kind) + self.name(name) + self.features(x)

        def ref(i):
            return z.gather(1, i[:, :, None].expand_as(z)) * (i != 0)[:, :, None]

        z = z + self.links(torch.cat([ref(a), ref(b)], -1))
        z = z + (kind == 8)[:, :, None] * self.phase(phase)[:, None]
        for block in self.blocks:
            z = block(z, (kind != 0)[:, None, None, :])
        z = self.norm(z)
        logits = self.policy(z).squeeze(-1)
        if self.combat is not None:
            logits = logits + self.combat(ids, x)
        return (
            logits.masked_fill(kind != 6, -1e9),
            self.value(z[:, 0]).squeeze(-1).tanh(),
        )


def describe(obs, k, counts):
    acts = [a[1].index(1) for a in obs["actions"]]
    a = acts[k]
    counts["choices"] += 1
    counts["max_turn"] = max(counts["max_turn"], obs["turn"])
    counts["last_hand"] = round(obs["state"][3] * 7)
    counts["max_tokens"] = max(
        counts["max_tokens"],
        len(obs["cards"]) + len(acts) + 1 + min(6, counts["choices"] - 1),
    )
    if 0 in acts:
        counts["priority"] += 1
        counts["pass"] += a == 0
        counts["land_available"] += 2 in acts
        counts["land"] += a == 2
        counts["cast"] += a in (4, 5)
        if a in (4, 5):
            name = obs["cards"][obs["actions"][k][0][0] - 1][1]
            counts["removal_or_burn"] += name in (
                "Lightning Bolt",
                "Shock",
                "Pacifism",
                "Doom Blade",
                "Murder",
                "Swords to Plowshares",
                "Unsummon",
                "Rift Bolt",
                "Chain Lightning",
            )
        counts["creature"] += int(a in (4, 5) and obs["actions"][k][1][35])
    if 15 in acts:
        enemies = [
            f for z, _, f, *_ in obs["cards"] if z == 2 and f[1] and f[9] and not f[8]
        ]
        f = obs["actions"][acts.index(15)][1]
        danger = any(e[16] >= f[43] - f[46] and e[17] - e[20] > f[42] for e in enemies)
        context = "open" if not enemies else "risk" if danger else "contested"
        for key in ("attack", context):
            counts[key + "_n"] += 1
            counts[key] += a == 15
        if not enemies and f[42] * 10 + 0.001 >= obs["state"][12] * 20:
            counts["apparent_lethal"] += 1
            counts["declined"] += a != 15
    if 17 in acts:
        counts["block_n"] += 1
        counts["block"] += a == 17
    if 12 in acts and counts["priority"] == 0 and not counts["attack_n"]:
        counts["mulligan_prompt"] += 1
        counts["redraw"] += a == 12


class Arena(Server):
    def __init__(self, net, cards, roles, models, training):
        super().__init__(net, dict(full=True, scratch=True), "cpu", training)
        self.cards, self.roles, self.models = cards, roles, models
        self.metrics = defaultdict(Counter)
        self.seconds = self.calls = self.positions = 0

    def prepare(self, obs, hist):
        return obs, encode(obs, hist, self.cards)

    @torch.inference_mode()
    def predict(self, requests):
        groups = defaultdict(list)
        for conn, hist, key, seat, (obs, row) in requests:
            groups[self.roles[key][seat]].append((conn, hist, key, seat, obs, row))
        for role, group in groups.items():
            if role != "random":
                start = time.monotonic()
                net = self.net if role == "live" else self.models[role]
                logits, values = net(*pack([v[-1] for v in group], "cpu"))
                logits, values = logits.numpy(), values.numpy()
                self.seconds += time.monotonic() - start
                self.calls += 1
                self.positions += len(group)
            for i, (conn, hist, key, seat, obs, row) in enumerate(group):
                ids, x, phase, offset, n = row
                rng = random.Random((key << 24) + (seat << 21) + len(hist[seat]))
                logp = value = None
                if role == "random":
                    k = rng.randrange(n)
                elif self.training and role != "effect":
                    y = logits[i, offset : offset + n].astype(np.float64)
                    prob = np.exp(y - y.max())
                    prob /= prob.sum()
                    k = rng.choices(range(n), prob)[0]
                    logp, value = float(np.log(prob[k])), float(values[i])
                else:
                    k = int(logits[i, offset : offset + n].argmax())
                describe(obs, k, self.metrics[key, seat])
                hist[seat].append((ids[offset + k, 1], x[offset + k].copy()))
                sample = (
                    (row, offset + k, logp, value)
                    if self.training and role == "live"
                    else None
                )
                self.samples[key].append((seat, k, sample))
                conn.sendall(bytes([k]))


def play(root, net, cards, jobs, roles, models, workers, train, arena=Arena):
    if train:
        assert all(len(j) == 2 for j in jobs)
    server = arena(net, cards, roles, models, train)

    def job(env):
        env["IRONSMITH_SCRATCH"] = "1"
        if all(len(j) == 2 for j in jobs):
            env.pop("IRONSMITH_MATCH_WEIGHTS", None)
        cmd = [
            root / "actor",
            "belief-play",
            root / "pool.json",
            root / "pilot.json",
            VALUE,
            str(workers),
        ]
        out = subprocess.run(
            cmd,
            input=json.dumps(jobs).encode(),
            env=env,
            stdout=subprocess.PIPE,
            timeout=1200,
            check=True,
        )
        return list(map(json.loads, out.stdout.splitlines()))

    t = time.monotonic()
    games = server.run(job)
    for j, g in zip(jobs, games, strict=True):
        seed = g["seed"]
        assert j[:2] == [seed, g["pair"]]
        for (s, k, _), executed in zip(
            server.samples[seed], g.pop("positions", []), strict=True
        ):
            assert [s, k] == executed
        g["metrics"] = [dict(server.metrics[seed, s]) for s in (0, 1)]
        g["roles"] = roles[seed]
        for seat, m in enumerate(g["metrics"]):
            m["redraw"] = g["events"][seat].get("mulligans", 0)
            m["mulligan_prompt"] = min(7, m["redraw"] + 1)
        if g["rejected"] and len(j) == 2:
            g["error"] = g["error"] or "payment rejected"
    return (
        games,
        server,
        dict(
            collection=time.monotonic() - t,
            inference=server.seconds,
            queries=server.positions,
            batches=server.calls,
        ),
    )


def trajectories(game, samples):
    if game["error"]:
        return []
    data = []
    for seat in range(2):
        reward = (
            0.0 if game["winner"] is None else (1.0 if seat == game["winner"] else -1.0)
        )
        following, adv = reward, 0.0
        for s, _, sample in reversed(samples):
            if s != seat or sample is None:
                continue
            row, slot, logp, v = sample
            adv = following - v + CONFIG["gae"] * adv
            data.append((row, slot, logp, v, adv, adv + v, reward))
            following = v
    return data


def length_bucket(sample):
    ids = sample[0][0]
    return (len(ids) - 1) // 8


def update(net, opt, data, rng, device, entropy_coef=None, supervision=None):
    if entropy_coef is None:
        entropy_coef = CONFIG["entropy"]
    t = time.monotonic()
    net.to(device)
    before = torch.nn.utils.parameters_to_vector(net.parameters()).detach().clone()
    stats = []
    values, advantages, returns, outcomes = np.array([r[3:] for r in data]).T
    normalized = (advantages - advantages.mean()) / (advantages.std() + 1e-8)
    stop = False
    for epoch in range(CONFIG["epochs"]):
        order = rng.permutation(len(data)).tolist()
        order.sort(key=lambda i: length_bucket(data[i]))
        m = CONFIG["minibatch"]
        chunks = [order[i : i + m] for i in range(0, len(data), m)]
        rng.shuffle(chunks)
        for ix in chunks:
            rows, slots, old, _, _, targets, _ = zip(*(data[i] for i in ix))
            if supervision is None:
                logits, pred = net(*pack(rows, device))
            else:
                from scratch_auxiliary import forward_loss

                logits, pred, extra = forward_loss(net, pack(rows, device), rows, supervision, device)
            logs = logits.log_softmax(-1)
            logp = logs.gather(1, torch.tensor(slots, device=device)[:, None]).flatten()

            def tensor(v):
                return torch.as_tensor(v, dtype=torch.float32, device=device)

            delta = logp - tensor(old)
            ratio = delta.exp()
            kl = (ratio - 1 - delta).mean()
            if kl.item() > CONFIG["target_kl"] * 1.5:
                stop = True
                break
            a = tensor(normalized[ix])
            clip = CONFIG["clip"]
            policy = -torch.minimum(
                ratio * a, ratio.clamp(1 - clip, 1 + clip) * a
            ).mean()
            value = F.mse_loss(pred, tensor(targets))
            ent = -(logs.exp() * logs).sum(1)
            loss = policy + CONFIG["value"] * value - entropy_coef * ent.mean()
            if supervision is not None:
                loss = loss + extra
            if hasattr(net,"guidance_loss"):
                loss = loss + net.guidance_loss(rows,logits,pred,[data[i][6] for i in ix])
            opt.zero_grad(set_to_none=True)
            loss.backward()
            grad = nn.utils.clip_grad_norm_(
                net.parameters(), 1.0, error_if_nonfinite=True
            )
            opt.step()
            stats.append(
                torch.stack(
                    [
                        policy,
                        value,
                        ent.mean(),
                        (ent / tensor([r[4] for r in rows]).log()).mean(),
                        kl,
                        ((ratio - 1).abs() > clip).float().mean(),
                        grad,
                        logp.exp().mean(),
                    ]
                )
                .detach()
                .cpu()
                .tolist()
            )
        if stop:
            break
    if not stats:
        raise RuntimeError("behavior and learner disagree")
    result = dict(
        zip(
            "policy value entropy normalized_entropy kl clipped grad sampled_probability".split(),
            np.mean(stats, 0).tolist(),
        )
    )
    result.update(
        delta=(torch.nn.utils.parameters_to_vector(net.parameters()).detach() - before)
        .norm()
        .item(),
        steps=len(stats),
        kl_stop=stop,
        advantage=np.quantile(advantages, [0, 0.1, 0.5, 0.9, 1]).tolist(),
        ev=float(1 - np.var(outcomes - values) / max(1e-8, np.var(outcomes))),
        lr=opt.param_groups[0]["lr"],
        optimize=time.monotonic() - t,
    )
    return result


def atomic(path, payload):
    tmp = path.with_suffix(".partial")
    if path.suffix == ".pt":
        torch.save(payload, tmp)
    else:
        tmp.write_text(json.dumps(payload, indent=2, allow_nan=False))
    os.replace(tmp, path)


def save(root, net, opt, state, rng):
    payload = dict(
        model=net.state_dict(),
        optimizer=opt.state_dict(),
        state=state,
        rng=rng.bit_generator.state,
        torch_rng=torch.get_rng_state(),
        config=CONFIG,
    )
    atomic(root / "latest.pt", payload)
    n = state["done"]
    if n % state.get("snapshot_every", 1000) == 0:
        path = root / f"{n}.pt"
        if not path.exists():
            os.link(root / "latest.pt", path)


def read(path):
    obj = torch.load(path, map_location="cpu", weights_only=True)
    assert obj["config"] == CONFIG
    return obj


def learner(state):
    if "guided_since" in state:
        from scratch_guided import Guided
        return Guided(state["joint_width"])
    if "aux_since" in state:
        from scratch_auxiliary import Auxiliary

        return Auxiliary(state["joint_width"])
    if "wide_since" in state:
        from scratch_wide import Wide

        return Wide(state["joint_width"])
    if "exchange_since" in state:
        from scratch_exchange import CombatWindow

        return CombatWindow(state["joint_width"])
    if "deck_since" in state:
        from scratch_decks import DeckWindow

        return DeckWindow(state["joint_width"])
    if "window_since" in state:
        from scratch_window import Window

        return Window(state["joint_width"])
    if "joint_since" in state:
        from scratch_effect import ContextTactical

        return ContextTactical(state["joint_width"])
    if "context_since" in state:
        from scratch_context import Context

        return Context()
    if "affinity_since" in state:
        from scratch_affinity import Affinity

        return Affinity()
    return Actor(combat="combat_since" in state)


def actor(path):
    obj = read(path)
    if "preference" in obj:
        from scratch_preference import Preference
        assert path.stem in ("latest","effect")
        net = Preference(obj["state"]["joint_width"],obj["preference"]["width"])
    elif "distilled" in obj:
        from scratch_distill import Distilled

        cfg = obj["distilled"]
        assert path.stem in ("latest", "effect")
        net = Distilled(obj["state"]["joint_width"], cfg["width"], cfg["margin"])
    elif "redraw_fit" in obj:
        from scratch_draw_model import Redraw

        assert path.stem in ("latest", "effect")
        net = Redraw(obj["state"]["joint_width"])
    elif "return_search" in obj:
        from scratch_return import Return

        assert path.stem in ("latest", "effect")
        net = Return(obj["state"]["effect_width"])
    elif "formation_fit" in obj:
        from scratch_formation import Formation

        assert path.stem in ("latest", "effect")
        net = Formation(obj["state"]["effect_width"])
    elif "priority_fit" in obj:
        from scratch_priority import PriorityLondon

        assert path.stem in ("latest", "effect")
        net = PriorityLondon(obj["state"]["effect_width"])
    elif "target_fit" in obj:
        from scratch_targets import TargetLondon

        assert path.stem in ("latest", "effect")
        net = TargetLondon(obj["state"]["effect_width"])
    elif "london" in obj:
        from scratch_london import London

        assert path.stem in ("latest", "effect")
        net = London(obj["state"]["effect_width"])
    elif "board_search" in obj:
        from scratch_plan import Planner

        assert path.stem in ("latest", "effect")
        net = Planner()
    elif "timing_fit" in obj and "effect" in obj:
        from scratch_blend import Blend

        assert path.stem in ("latest", "effect")
        net = Blend(obj["state"]["effect_width"])
    elif "timing_fit" in obj:
        from scratch_timing import Timing

        assert path.stem in ("latest", "effect")
        net = Timing()
    elif "keep" in obj and "effect" in obj:
        from scratch_combine import Combined

        assert path.stem in ("latest", "effect")
        net = Combined(obj["state"]["effect_width"])
    elif "keep" in obj:
        from scratch_keep import Keep

        assert path.stem in ("latest", "effect")
        net = Keep()
    elif "effect_width" in obj["state"] and "context_since" in obj["state"]:
        from scratch_effect import ContextTactical

        assert path.stem in ("latest", "effect")
        net = ContextTactical(obj["state"]["effect_width"])
    elif "effect_width" in obj["state"] and "affinity_since" in obj["state"]:
        from scratch_effect import Tactical

        assert path.stem in ("latest", "effect")
        net = Tactical(obj["state"]["effect_width"])
    elif "effect_width" in obj["state"]:
        from scratch_effect import Improved

        assert path.stem in ("latest", "effect")
        net = Improved(obj["state"]["effect_width"])
    else:
        net = learner(obj["state"])
        assert path.stem == "latest" or int(path.stem) == obj["state"]["done"]
    net.load_state_dict(obj["model"])
    return net.eval()


def start(root):
    root.mkdir(parents=True)
    torch.manual_seed(SEED)
    for src, dst in [
        (POOL, "pool.json"),
        (PILOT, "pilot.json"),
        (ROOT / "actor", "actor"),
    ]:
        shutil.copy2(src, root / dst)
    pool = json.loads((root / "pool.json").read_text())
    assert pool["decks"] == list(
        map(json.loads, (LAB / "creature-decks.jsonl").read_text().splitlines())
    )
    names = sorted(
        {n for d in pool["decks"] for n in d["main"]} | {"Soldier", "Spirit"}
    )
    net = Actor()
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    (root / "source.diff").write_bytes(
        subprocess.check_output(["git", "diff", "--", str(LAB.parent)])
    )
    shutil.copy2(__file__, root / "scratch.py")
    atomic(
        root / "config.json",
        dict(
            **CONFIG,
            revision=revision,
            torch=str(torch.__version__),
            parameters=sum(p.numel() for p in net.parameters()),
            hashes={
                f: digest(root / f)
                for f in [
                    "actor",
                    "pool.json",
                    "pilot.json",
                    "scratch.py",
                    "source.diff",
                ]
            },
        ),
    )
    save(
        root,
        net,
        torch.optim.AdamW(net.parameters(), lr=CONFIG["lr"]),
        dict(
            done=0,
            positions=0,
            cursor=0,
            cards={name: i + 2 for i, name in enumerate(names)},
            history=[],
        ),
        np.random.default_rng(SEED),
    )


def jobs_for(cursor, n, rng, done):
    first = cursor // 64
    panel = []
    for r in range(first, (cursor + n - 1) // 64 + 1):
        pairings = list(schedule(8, TRAIN + r, 1))
        panel.extend(
            (TRAIN + 2 * (64 * r + i), pair) for i, (_, pair) in enumerate(pairings)
        )
    panel = panel[cursor % 64 : cursor % 64 + n]
    jobs = [[key, pair] for key, pair in panel]
    roles = {key: ["live", "live"] for key, _ in jobs}
    if done >= 1000:
        history = list(range(0, done // 1000 * 1000, 1000))
        recent = int(rng.choice(history[-3:]))
        old = int(rng.choice(history[:-3] or history[:1]))
        for j, i in enumerate(rng.permutation(n)[: n // 2]):
            roles[jobs[i][0]][j % 2] = recent if j < 0.3 * n else old
    return jobs, roles


def include_challenger(roles, n):
    # Replace 20% of the entire batch from the frozen pool, alternating
    # seats. Never substitute a live action, even in two-learner games.
    count = n // 10
    for seat in [0, 1]:
        keys = [k for k, seats in roles.items() if seats[seat] != "live"]
        for k in keys[:count]:
            assert roles[k][1 - seat] == "live"
            roles[k][seat] = "effect"


def train(root, limit, workers, device):
    ck = read(root / "latest.pt")
    if "board_search" in ck or "effect" in ck or "keep" in ck or "timing_fit" in ck:
        raise ValueError("paired model is for evaluation only")
    state = ck["state"]
    if "separate_critic" in state and play.__module__!="__main__":
        raise RuntimeError("Use the saved training-only critic launcher")
    if "guided_since" in state and play.__module__!="__main__":
        raise RuntimeError("Use the saved tree training launcher")
    net = learner(state).to(device)
    net.load_state_dict(ck["model"])
    params = list(net.parameters())
    if "context_since" in state:
        guided_group = None
        if "guided_since" in state:
            assert params[-1] is net.search_policy.weight
            guided_group = dict(params=params[-1:], lr=state["guide_lr"])
            params = params[:-1]
        aux_group = None
        if "aux_since" in state:
            count = len(list(net.future.parameters()))
            assert params[-count] is net.future[0].weight
            aux_group = dict(params=params[-count:], lr=state["aux_lr"])
            params = params[:-count]
        exchange_group = None
        if "exchange_since" in state:
            count = len(list(net.exchange.parameters()))
            assert params[-count] is net.exchange.identity.weight
            exchange_group = dict(params=params[-count:], lr=state["exchange_lr"])
            params = params[:-count]
        deck_group = None
        if "deck_since" in state:
            count = len(list(net.special.parameters()))
            assert params[-count] is net.special[0].weight
            deck_group = dict(params=params[-count:], lr=state["deck_lr"])
            params = params[:-count]
        window_group = None
        if "window_since" in state:
            assert params[-1] is net.window.weight
            window_group = dict(params=params[-1:], lr=state["window_lr"])
            params = params[:-1]
        combat_group = None
        if "joint_since" in state:
            assert params[-1] is net.effect.weight
            combat_group = dict(params=params[-1:], lr=state["joint_lr"])
            params = params[:-1]
        index = next(i for i, p in enumerate(params) if p is net.affinity.weight)
        params = [
            dict(params=params[:index]),
            dict(params=params[index : index + 1], lr=state["affinity_lr"]),
            dict(params=params[index + 1 :], lr=state["context_lr"]),
        ]
        if combat_group is not None:
            params.append(combat_group)
        if window_group is not None:
            params.append(window_group)
        if deck_group is not None:
            params.append(deck_group)
        if exchange_group is not None:
            params.append(exchange_group)
        if aux_group is not None:
            params.append(aux_group)
        if guided_group is not None:
            params.append(guided_group)
    elif "affinity_since" in state:
        assert params[-1] is net.affinity.weight
        params = [
            dict(params=params[:-1]),
            dict(params=params[-1:], lr=state["affinity_lr"]),
        ]
    opt = torch.optim.AdamW(params, lr=CONFIG["lr"])
    opt.load_state_dict(ck["optimizer"])
    rng = np.random.default_rng()
    rng.bit_generator.state = ck["rng"]
    torch.set_rng_state(ck["torch_rng"])
    locked = root / "assigned-roles.json"
    assignments = json.loads(locked.read_text()) if locked.exists() else {}
    if "challenger" in state:
        assert digest(root / "effect.pt") == state["challenger"]
    while state["done"] < limit and not (root / "PAUSE").exists():
        t = time.monotonic()
        done = state["done"]
        n = min(CONFIG["games"], limit - done, 1000 - done % 1000)
        jobs, roles = jobs_for(state["cursor"], n, rng, done)
        if assignments:
            for key, pair in jobs:
                spec = assignments[str(key)]
                assert spec["pair"] == pair and "live" in spec["roles"]
                assert all(
                    v == "live" or (v == "effect" and "challenger" in state) or (type(v) == int and 0 <= v <= done)
                    for v in spec["roles"]
                )
                roles[key] = spec["roles"]
        if "challenger" in state and not assignments:
            if state.get("league"):
                for seats in roles.values():
                    for i, role in enumerate(seats):
                        if role != "live":
                            assert seats[1-i] == "live"
                            seats[i] = "effect"
            else:
                include_challenger(roles, n)
        rival_path = root / "effect.pt"
        if "population" in state:
            from scratch_population import pick, account
            assert assignments and limit <= 400000
            rival_name, probability = pick(state)
            entry = state["population"][rival_name]
            rival_path = root / entry["path"]
            assert digest(rival_path) == entry["sha"]
        models = {
            k: actor(rival_path if k == "effect" else root / f"{k}.pt")
            for k in set(sum(roles.values(), []))
            if k != "live"
        }
        frozen = learner(state)
        frozen.load_state_dict(net.state_dict())
        games, server, timing = play(
            root, frozen, state["cards"], jobs, roles, models, workers, True
        )
        atomic(root / f"batch-{state['cursor']:07d}.json", games)
        good = [g for g in games if not g["error"]]
        if not good or len(good) < 0.9 * n:
            raise ValueError(Counter(g["error"] for g in games))
        data = [
            sample
            for g in good
            for sample in trajectories(g, server.samples[g["seed"]])
        ]
        metrics = Counter()
        for g in good:
            for s, role in enumerate(g["roles"]):
                if role == "live":
                    metrics.update(g["metrics"][s])
        metrics["turns"] = sum(g["end"][0] for g in good)
        metrics["max_tokens"] = max(
            m.get("max_tokens", 0) for g in good for m in g["metrics"]
        )
        entropy_coef = state.get("entropy_coef", CONFIG["entropy"])
        supervision = None
        if "aux_since" in state:
            from scratch_auxiliary import labels

            supervision = labels(good, server.samples)
            assert len(supervision) == len(data)
        stats = update(net, opt, data, rng, device, entropy_coef, supervision)
        if supervision is not None:
            stats["aux_labels"] = np.sum([m for t,m in supervision.values()],axis=0).tolist()
        if "population" in state:
            stats["population"] = dict(account(state, rival_name, games), probability=probability)
        stats["entropy_coef"] = entropy_coef
        state["cursor"] += n
        state["done"] += len(good)
        state["positions"] += len(data)
        row = dict(
            done=state["done"],
            positions=state["positions"],
            batch=len(good),
            samples=len(data),
            errors=n - len(good),
            seconds=time.monotonic() - t,
            metrics=metrics,
            **stats,
            **timing,
        )
        state["history"].append(row)
        save(root, net, opt, state, rng)
        atomic(root / "history.json", state["history"])
        report(root)
        print(json.dumps(row), flush=True)
        if state["done"] in MILESTONES:
            break


def interval(pairs):
    if not pairs:
        return None
    if len(set(pairs)) == 1:
        # A bootstrap of identical deals is falsely precise. At an endpoint
        # bound P(any success/failure) using the exact binomial tail.
        bound = 0.025 ** (1 / len(pairs))
        if pairs[0] == 0:
            return [0.0, 1 - bound]
        if pairs[0] == 1:
            return [bound, 1.0]
        radius = np.sqrt(np.log(40) / (2 * len(pairs)))
        return [float(max(0, 0.5 - radius)), float(min(1, 0.5 + radius))]
    return np.quantile(
        np.random.default_rng(43).choice(pairs, (20000, len(pairs))).mean(1),
        [0.025, 0.975],
    ).tolist()


def summary(results):
    totals = Counter()
    groups = defaultdict(Counter)
    pairs = []
    for left, right in zip(results[::2], results[1::2], strict=True):
        assert (left["seed"], left["pair"], left["seat"], right["seat"]) == (
            right["seed"],
            right["pair"],
            0,
            1,
        )
        score = []
        for g in [left, right]:
            seat = g["seat"]
            outcome = (
                "errors"
                if g["error"]
                else (
                    "draws"
                    if g["winner"] is None
                    else "wins" if g["winner"] == seat else "losses"
                )
            )
            totals[outcome] += 1
            for col in [
                f"seat{seat}",
                f"deck{g['pair'][seat]}",
                f"{g['pair'][seat]}-{g['pair'][1-seat]}",
            ]:
                groups[col][outcome] += 1
            if not g["error"]:
                score.append(float(outcome == "wins"))
            elif "timeout" in g["error"]:
                totals["timeouts"] += 1
        if len(score) == 2:
            pairs.append(sum(score) / 2)
            totals[["swept_against", "split", "sweep"][int(sum(score))]] += 1
    return dict(
        **{
            k: totals[k]
            for k in "wins losses draws errors timeouts sweep split swept_against".split()
        },
        complete_pairs=len(pairs),
        scheduled=len(results),
        rate=totals["wins"] / len(results),
        paired_rate=float(np.mean(pairs)) if pairs else None,
        ci=interval(pairs),
        interval_method=(
            "paired bootstrap" if len(set(pairs)) > 1 else "conservative deal bound"
        ),
        breakdown=groups,
        mean_ms=(
            float(np.mean(durations))
            if (durations := [g["ms"] for g in results if g["ms"] is not None])
            else None
        ),
    )


def evaluate(root, n, opponent, count, workers, test=False):
    assert count % 2 == 0 and (not test or n == 100000)
    path = root / f"{n}.pt"
    net = actor(path)
    cards = read(path)["state"]["cards"]
    rival = None
    if opponent in ("control", "matched"):
        rival = root / opponent / f"{n}.pt"
    elif opponent not in ("random", "ui"):
        rival = root / f"{int(opponent)}.pt"
    models = {} if rival is None else {opponent: actor(rival)}
    deals = list(schedule(8, TEST if test else DEV, 1 + count // 128))[: count // 2]
    dest = root / ("test" if test else "dev") / f"{n}-{opponent}-{count}"
    plan = dict(
        deals=[[seed, pair] for seed, pair in deals],
        checkpoint=digest(path),
        opponent=opponent,
        opponent_hash=digest(rival) if rival else None,
    )
    if dest.exists():
        if (dest / "summary.json").exists() or json.loads(
            (dest / "schedule.json").read_text()
        ) != plan:
            raise FileExistsError(dest)
    else:
        dest.mkdir(parents=True)
        atomic(dest / "schedule.json", plan)
    seats = [[], []]
    timing = Counter()
    size = 32 if opponent == "ui" else 128
    for offset in range(0, len(deals), size):
        chunk = deals[offset : offset + size]
        for seat in [0, 1]:
            saved = dest / f"chunk-{offset}-{seat}.json"
            if saved.exists():
                result = json.loads(saved.read_text())
                games, times = result["games"], result["times"]
            else:
                if (root / "PAUSE").exists():
                    return
                jobs = [
                    [key, p] + ([1 - seat] if opponent == "ui" else [])
                    for key, p in chunk
                ]
                roles = {
                    key: (["live", opponent] if seat == 0 else [opponent, "live"])
                    for key, _ in chunk
                }
                try:
                    games, _, times = play(
                        root, net, cards, jobs, roles, models, workers, False
                    )
                except (
                    subprocess.TimeoutExpired,
                    subprocess.CalledProcessError,
                ) as err:
                    reason = (
                        "timeout"
                        if isinstance(err, subprocess.TimeoutExpired)
                        else "native process failure"
                    )
                    games = [
                        dict(seed=key, pair=pair, error=reason, winner=None, ms=None)
                        for key, pair in chunk
                    ]
                    times = {}
                    (dest / f"failure-{offset}-{seat}.txt").write_text(str(err))
                atomic(saved, dict(games=games, times=times))
            assert [(g["seed"], g["pair"]) for g in games] == chunk
            timing.update(times)
            seats[seat].extend(games)
        atomic(
            dest / "partial.json",
            summary(
                [
                    dict(g, seat=k, bots=opponent)
                    for pair in zip(*seats, strict=True)
                    for k, g in enumerate(pair)
                ]
            ),
        )
    for k, games in enumerate(seats):
        atomic(dest / f"seat{k}.json", games)
    rows = [
        dict(g, seat=k, bots=opponent)
        for pair in zip(*seats, strict=True)
        for k, g in enumerate(pair)
    ]
    (dest / "raw.jsonl").write_text("".join(json.dumps(g) + "\n" for g in rows))
    stats = summary(rows)
    stats.update(
        checkpoint=n,
        opponent=opponent,
        timing=timing,
        inference_ms=1000 * timing["inference"] / max(1, timing["queries"]),
    )
    metrics = Counter()
    for g in rows:
        if not g["error"]:
            metrics.update(g["metrics"][g["seat"]])
    stats["behavior"] = metrics
    atomic(dest / "summary.json", stats)
    report(root)
    print({k: v for k, v in stats.items() if k != "breakdown"})


def panel(root, n, workers):
    """Evaluate fixed deals. Never train or resume automatically."""
    assert n in MILESTONES
    size = 128 if n < 5000 else 512 if n in (25000, 50000, 75000) else 256
    ui = 64 if n < 5000 else 256 if n in (10000, 25000, 50000, 75000) else 128
    if n == 100000:
        size = ui = 1024
    prior = [k for k in MILESTONES if k < n]
    planned = {"random": size}
    if prior:
        planned["0"] = size
        earlier = [s for s in (10000, 25000, 50000) if s < n]
        rows = [json.loads(f.read_text()) for f in root.glob("dev/*/summary.json")]
        ui_rows = [
            r
            for r in rows
            if r["opponent"] == "ui" and r["checkpoint"] < n and r["errors"] == 0
        ]
        strongest = (
            max(ui_rows, key=lambda r: r["rate"])["checkpoint"] if ui_rows else 0
        )
        for old in [prior[-1], strongest, *earlier]:
            planned.setdefault(str(old), 128)
    planned["ui"] = ui
    for opponent, count in planned.items():
        if (root / "PAUSE").exists():
            break
        dest = root / "dev" / f"{n}-{opponent}-{count}"
        if (dest / "summary.json").exists():
            continue
        evaluate(
            root, n, opponent, count, workers if opponent != "ui" else min(workers, 4)
        )
    report(root)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["start", "train", "eval", "report", "panel"])
    parser.add_argument("root", type=Path)
    parser.add_argument("--workers", type=int, default=8)
    parser.add_argument("--limit", type=int, default=1000)
    parser.add_argument("--device", default="cpu")
    parser.add_argument("--checkpoint", type=int, default=0)
    parser.add_argument("--opponent", default="random")
    parser.add_argument("--count", type=int, default=128)
    parser.add_argument("--test", action="store_true")
    args = parser.parse_args()
    torch.set_num_threads(1)
    if args.mode == "start":
        start(args.root)
    if args.mode == "train":
        train(args.root, args.limit, args.workers, args.device)
    if args.mode == "eval":
        evaluate(
            args.root,
            args.checkpoint,
            args.opponent,
            args.count,
            args.workers,
            args.test,
        )
    if args.mode == "panel":
        panel(args.root, args.checkpoint, args.workers)
    if args.mode == "report":
        report(args.root)


def report(root):
    h = read(root / "latest.pt")["state"]["history"]
    runs = sorted(
        (
            json.loads(
                (
                    f.with_name("stats-v2.json")
                    if f.with_name("stats-v2.json").exists()
                    else f
                ).read_text()
            )
            for f in root.glob("dev/*/summary.json")
        ),
        key=lambda s: (s["checkpoint"], s["opponent"]),
    )
    atomic(
        root / "crossplay.json",
        [
            {
                k: s.get(k)
                for k in (
                    "checkpoint",
                    "opponent",
                    "wins",
                    "losses",
                    "draws",
                    "errors",
                    "scheduled",
                    "rate",
                    "ci",
                )
            }
            for s in runs
        ],
    )
    lines = [
        "<!doctype html><meta charset=utf-8><meta http-equiv=refresh content=60><title>IronSmith · scratch PPO</title>",
        """<style>body{font:16px system-ui;background:#f7f7f3;color:#142533;margin:4vw auto;max-width:1100px}
        svg{background:white;width:100%}section{display:grid;grid-template-columns:repeat(auto-fit,minmax(310px,1fr));gap:18px}
        td,th{padding:8px 16px;border-bottom:1px solid #ccd4d7;text-align:right}
        table{border-collapse:collapse}text{font:12px system-ui;fill:#364e5a}</style>""",
        "<h1>IronSmith · scratch PPO</h1>",
    ]
    if h:
        elapsed = sum(r["seconds"] for r in h)
        done = h[-1]["done"]
        lines.append(
            f"<p>{done:,} games · {h[-1]['positions']:,} learning decisions · {done/elapsed:.2f} games/s · {sum(r['errors'] for r in h)} excluded attempts</p>"
        )
    lines.append(
        "<h2>Greedy development results</h2><table><tr><th>Games trained<th>Opponent<th>W–L–D<th>Errors<th>Win rate<th>Paired 95% CI"
    )
    for s in runs:
        ci = "—" if not s["ci"] else " – ".join(f"{v:.1%}" for v in s["ci"])
        lines.append(
            f"""<tr><td>{s['checkpoint']}<td>{s['opponent']}<td>{s['wins']}–{s['losses']}–{s['draws']}<td>{s['errors']}<td>{s['rate']:.1%}<td>{ci}"""
        )
    lines.append(
        "</table><p>Rate counts every scheduled game. Intervals resample complete deals. Constant outcomes use conservative deal bounds.</p><section>"
    )
    for r in h:
        m = Counter(r["metrics"])
        for k in (
            "attack",
            "open",
            "risk",
            "contested",
            "block",
            "land",
            "pass",
            "redraw",
        ):
            denom = {
                "land": "land_available",
                "pass": "priority",
                "redraw": "mulligan_prompt",
            }.get(k, k + "_n")
            if m[denom]:
                r[k] = m[k] / m[denom]
        r["games/s"] = r["batch"] / r["seconds"]
        r["positions/s"] = r["samples"] / r["seconds"]
        r["casts/game"] = m["cast"] / r["batch"]
        r["turns/game"] = m["turns"] / r["batch"]
    for key in [
        "attack",
        "open",
        "risk",
        "contested",
        "block",
        "land",
        "pass",
        "redraw",
        "casts/game",
        "turns/game",
        "policy",
        "value",
        "ev",
        "entropy",
        "normalized_entropy",
        "kl",
        "clipped",
        "grad",
        "sampled_probability",
        "delta",
        "games/s",
        "positions/s",
        "collection",
        "inference",
        "optimize",
    ]:
        xy = [(r["done"], r[key]) for r in h if key in r]
        if not xy:
            continue
        lo = min(0, min(y for x, y in xy))
        hi = max(1e-8, max(y for x, y in xy))
        pts = " ".join(
            f"{50+x/done*262:.1f},{115-98*(y-lo)/(hi-lo):.1f}" for x, y in xy
        )
        lines.append(
            f"""<div><h3>{key.replace('_',' ')} · {xy[-1][1]:.3g}</h3>
        <svg viewBox="0 0 330 145"><path stroke="#bcc9c6" fill="none" d="M49 15V116H315"/>
        <text x="3" y="20">{hi:.3g}</text><text x="3" y="115">{lo:.3g}</text>
        <text x="49" y="134">0</text><text x="310" text-anchor="end" y="134">{done:,} games</text>
        <polyline points="{pts}" stroke="#087765" stroke-width="2" fill="none"/></svg></div>"""
        )
    lines.append("</section>")
    tmp = root / f"progress-{os.getpid()}.tmp"
    tmp.write_text("\n".join(lines))
    os.replace(tmp, root / "progress.html")


if __name__ == "__main__":
    main()
