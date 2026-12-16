"""Add supervised examples of multi-step decisions before comparing the models."""

import gzip, json, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from rollouts import pairs


def collect(i):
    pair = pairs[i]
    path = Path("bridge") / f"{i:04}.json.gz"
    if path.exists():
        return
    seeds = [125400000 + 100 * i + j for j in range(2)]
    cmd = [
        "./actor",
        "collect-full125",
        "train.json",
        *map(str, pair),
        "v115.json",
        "names.json",
    ]
    lines = subprocess.run(
        cmd,
        input="".join(f"{s}\n" for s in seeds),
        text=True,
        capture_output=True,
        check=True,
    ).stdout.splitlines()
    games = list(map(json.loads, lines))
    assert [g["seed"] for g in games] == seeds
    with gzip.open(path.with_suffix(".tmp"), "wt") as out:
        json.dump(games, out, separators=(",", ":"))
    path.with_suffix(".tmp").replace(path)
    rows = [r for g in games if not g["error"] for r in g["rows"]]
    print(
        i,
        len(rows),
        sum("sequence" in r for r in rows),
        sum("alternative" in r for r in rows),
        flush=True,
    )


def tune():
    import torch
    from network import model, restore, PIN, vocabulary_hash
    from scale125 import (
        WIDTHS,
        DEVICE,
        load,
        records,
        minibatches,
        copy_to_device,
        objective,
        validate,
    )

    meta = json.loads(Path("training.json").read_text())
    # The supplemental games have their own seeds. Retain search targets in
    # this phase so the teacher does not overwrite the small expert panel.
    extra = [
        r for i in range(len(pairs)) for g in load(i, "bridge") for r in records(g)
    ]
    expert = [
        r
        for i in range(meta["expert_games"])
        for g in load(i, "experts16")
        for r in records(g)
    ]
    valid = [
        r
        for i in range(48)
        for g in load(i)
        if g["seed"] % 100 == 5
        for r in records(g)
    ]
    nets = {w: restore(f"v125-{w}-train.pt").to(DEVICE).train() for w in WIDTHS}
    opts = {
        w: torch.optim.AdamW(net.parameters(), lr=0.0001 * (32 / w) ** 0.5)
        for w, net in nets.items()
    }
    for b in minibatches(extra + expert * 3, 81125):
        batch = copy_to_device(b)
        for w, net in nets.items():
            opt = opts[w]
            opt.zero_grad(set_to_none=True)
            loss, _ = objective(net, batch)
            loss.backward()
            torch.nn.utils.clip_grad_norm_(net.parameters(), 1.0)
            opt.step()
    results = validate(nets, valid)
    for w, net in nets.items():
        name = f"v125-{w}"
        trainable = net.cpu().state_dict()
        config = model.Config(width=w, ffn=w * 4)
        # Removing the train-only Q head does not change the four inference outputs.
        state = {k: v for k, v in trainable.items() if not k.startswith("q.")}
        torch.save(
            dict(
                net=state,
                config=model.config_dict(config),
                pin=PIN,
                vocab=vocabulary_hash(),
                epoch=19,
            ),
            name + ".pt",
        )
        restored = restore(name + ".pt")
        results[w]["parameters"] = model.parameters(restored)
        with torch.no_grad():
            x = next(minibatches(valid[:128], 12))[:6]
            for a, b in zip(net.eval()(*x), restored(*x), strict=True):
                torch.testing.assert_close(a, b, rtol=0, atol=0)
    print("supplement", len(extra), results, flush=True)
    Path("bridge.json").write_text(
        json.dumps(
            dict(added=len(extra), expert_replay=3 * len(expert), results=results),
            indent=2,
        )
    )


if __name__ == "__main__":
    if sys.argv[1] == "fit":
        tune()
    else:
        Path("bridge").mkdir(exist_ok=True)
        with ThreadPoolExecutor(int(sys.argv[1])) as pool:
            list(pool.map(collect, range(len(pairs))))
