"""Export compact weights and audit a standalone Rust scorer on every validation observation."""

import argparse, gzip, json, os, struct, subprocess
from hashlib import sha256
from zipfile import ZIP_DEFLATED, ZipFile
from pathlib import Path
import numpy as np
import torch
from jepa_features import vocabulary_hash, unpack, encode
from jepa_policy import Policy


def export(file, dest):
    p = Policy(str(file))
    if not p.compact:
        raise ValueError("direct compact policy required")
    tensors = []
    for name in (
        "context.0",
        "context.1",
        "action.0",
        "action.1",
        "joint.0",
        "joint.1",
        "joint.3",
        "effect",
        "goal.0",
        "goal.2",
        "direct",
    ):
        layer = p.net.get_submodule(name)
        tensors.extend([layer.weight.detach(), layer.bias.detach()])
    if sum(t.numel() for t in tensors) != 75009 or p.table.shape[1] != 64:
        raise ValueError("unsupported architecture")
    raw = (
        b"ISJEPA01" + bytes.fromhex(vocabulary_hash()) + struct.pack("<I", len(p.table))
    )
    with dest.open("xb") as f:
        f.write(raw)
        for v in tensors + [p.table]:
            if not v.isfinite().all():
                raise ValueError("nonfinite weight")
            f.write(v.numpy().astype("<f4", copy=False).tobytes())
    return p


@torch.inference_mode()
def reference(net, table, raw):
    data = encode(None, unpack(raw))
    n = data["count"]
    start = n.cumsum() - n
    scores = [None] * len(raw)
    for k in np.unique(n):
        i = np.flatnonzero(n == k)
        ix = start[i, None] + np.arange(k)
        s = net(
            torch.from_numpy(data["state"][i]),
            torch.from_numpy(data["option"][ix]),
            table[data["card"][ix]],
            None,
        )[0]
        for j, logits in zip(i, s):
            scores[j] = logits.numpy()
    return scores


def check(player, weights, exe):
    cmd = [str(exe.resolve()), str(weights), vocabulary_hash()]
    samples = []
    for i in range(48):
        with gzip.open(f"teacher/{i:04}.json.gz") as f:
            g = json.load(f)[5]
        if g["error"] or g["seed"] != 125000005 + i * 100:
            raise ValueError("validation")
        samples.extend(r["x"] for r in g["rows"])
    env = dict(os.environ, JEPA_AUDIT="1")
    max_diff = 0.0
    ns = []
    changed = 0
    for i in range(0, len(samples), 384):
        group = samples[i : i + 384]
        expect = reference(player.net, player.table, [bytes.fromhex(x) for x in group])
        lines = subprocess.run(
            cmd,
            input="\n".join(group) + "\n",
            text=True,
            capture_output=True,
            env=env,
            check=True,
        ).stdout.splitlines()
        for line, ref in zip(lines, expect, strict=True):
            action, elapsed, logits = json.loads(line)
            if len(logits) != len(ref) or action != np.argmax(logits):
                raise ValueError("wrong action set")
            changed += int(action != np.argmax(ref))
            max_diff = max(max_diff, float(np.max(abs(logits - ref))))
            ns.append(elapsed)
    for bad in ["00", samples[0][:-4], samples[0][:12] + "00" + samples[0][14:]]:
        r = subprocess.run(cmd, input=bad + "\n", text=True, capture_output=True)
        if not r.returncode or r.stdout:
            raise ValueError("accepted invalid observation")
    if not subprocess.run(
        cmd[:2] + ["00" * 32], input="", text=True, capture_output=True
    ).returncode:
        raise ValueError("accepted wrong vocabulary")
    result = dict(
        observations=len(samples),
        changed=changed,
        max_logit_error=max_diff,
        median_us=float(np.median(ns) / 1000),
        p90_us=float(np.percentile(ns, 90) / 1000),
    )
    print(result)
    if changed or max_diff > 1e-4:
        raise ValueError("parity failure")
    weights.with_suffix(".audit.json").write_text(json.dumps(result, indent=2))


def bundle(weights, dest):
    """Package just the direct Rust policy and a public-format smoke test."""
    src = Path(__file__).resolve().parent
    repo = src.parents[4]
    with gzip.open("teacher/0000.json.gz") as f:
        sample = json.load(f)[5]["rows"][0]["x"]
    files = {
        "compact.bin": weights.read_bytes(),
        "audit.json": weights.with_suffix(".audit.json").read_bytes(),
        "names.json": Path("names.json").read_bytes(),
        "example.hex": (sample + "\n").encode(),
        "README.md": b"""# IronSmith compact JEPA policy

This is the direct player for the v125 Cantrip adapter. It needs Rust
with edition 2024 support. It has no Cargo or Python dependencies.

```sh
shasum -a 256 -c SHA256SUMS
rustc --edition 2024 -O -D warnings jepa_score.rs -o jepa-score
vocab=$(shasum -a 256 names.json | cut -d ' ' -f 1)
./jepa-score compact.bin "$vocab" < example.hex
```

Each input line is the hex x field of one schema-4 observation. The output
is a zero-based index into that observation's ordered legal options. Reuse
one process for multiple prompts. The supplied example contains only x.

For integration, use CompactPolicy::load with the model bytes and the
SHA-256 digest of the exact names.json used to encode observations. Pass
raw observation bytes to choose or logits. The caller supplies the engine,
v125 observation adapter, action mapping and fallback for unsupported
prompts. No search or value estimate is supplied.

The included audit compares all validation decisions with PyTorch. Timings
cover decoding the binary observation and computing logits inside Rust.
""",
    }
    for name in ("jepa_native.rs", "jepa_score.rs"):
        files[name] = (src / name).read_bytes()
    for name in ("LICENSE.md", "LICENSE-BSL-1.1.md", "LICENSE-AGPL-3.0-or-later"):
        files[name] = (repo / name).read_bytes()
    files["SHA256SUMS"] = "".join(
        f"{sha256(data).hexdigest()}  {key}\n" for key, data in files.items()
    ).encode()
    with ZipFile(dest, "x", compression=ZIP_DEFLATED) as archive:
        for key, data in files.items():
            archive.writestr(key, data)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=Path)
    p.add_argument("dest", type=Path)
    p.add_argument("--check", type=Path)
    p.add_argument("--bundle", type=Path)
    args = p.parse_args()
    if args.bundle and not args.check:
        p.error("--bundle requires --check")
    player = export(args.source, args.dest)
    if args.check:
        check(player, args.dest, args.check)
        if args.bundle:
            bundle(args.dest, args.bundle)
