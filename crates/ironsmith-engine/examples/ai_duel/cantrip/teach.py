"""Verify Cantrip Tiny, score live IronSmith combat menus and distill a separate student."""
import argparse
import json
from pathlib import Path
import struct
import subprocess
import sys

import numpy as np
import onnxruntime as ort

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import train_plans

from prepare import PIN, HASHES, verify


def unpack(raw):
    """cantrip-obs compact layout, including legacy schema 2 for Tiny references."""
    version, bucket, length, first, options, capped = raw[:6]
    if (version not in (2, 4) or bucket not in (32, 64, 128)
            or not 0 < options <= first + options <= length <= bucket or (version == 4 and capped)):
        raise ValueError("invalid or truncated Cantrip observation")
    x = dict(kind=np.zeros(bucket, np.int64), card=np.zeros(bucket, np.int64),
             cats=np.zeros((bucket, 9), np.int64), ptrs=np.full((bucket, 4), 255, np.int64),
             nums=np.zeros((bucket, 96), np.float32), legal=np.zeros(bucket, bool))
    offset = 6 + (options+7)//8
    bits = int.from_bytes(raw[6:offset], "little")
    for i in range(options):
        x["legal"][first+i] = bool(bits & (1 << i))
    for i in range(length):
        x["kind"][i], x["card"][i] = struct.unpack_from("<BH", raw, offset)
        x["cats"][i] = list(raw[offset+3:offset+12])
        x["ptrs"][i] = list(raw[offset+12:offset+16])
        mask = int.from_bytes(raw[offset+16:offset+28], "little")
        offset += 28
        while mask:
            bit = mask & -mask
            x["nums"][i, bit.bit_length()-1] = struct.unpack_from("<e", raw, offset)[0]
            mask -= bit
            offset += 2
    if offset != len(raw) or not x["legal"].any():
        raise ValueError("invalid Cantrip payload or empty legal set")
    if version == 4:
        # Cantrip's LegacySnowInputV2 compatibility path. The graph predates
        # snow counters, cost provenance, mana abilities and block capacity.
        kind, nums = x["kind"], x["nums"]
        nums[kind == 2, 25:31] = 0
        nums[kind == 1, 31:33] = 0
        nums[kind == 7, 29:46] = 0
        nums[kind == 7, 80] = 0
        x["ptrs"][kind == 7, 2:] = 255
        for slot, code in ((4, 27), (7, 29)):
            x["cats"][x["cats"][:, slot] == code, slot] = 0
    return x


class Teacher:
    def __init__(self, root):
        for name, digest in HASHES.items():
            if not name.endswith(".rs"):
                verify(root/name, digest)
        manifest = json.loads((root/"manifest.json").read_text())
        cards = json.loads((root/"cards.json").read_text())
        if (manifest["schema"] != 2 or manifest["encoder_hash"] != "6c8e810d37df2b8e"
                or cards["hash"] != manifest["text_hash"]):
            raise ValueError("incompatible teacher layout or card index")
        self.forest = cards["names"].index("Forest") + 1
        opts = ort.SessionOptions()
        opts.intra_op_num_threads = opts.inter_op_num_threads = 1
        self.models = {n: ort.InferenceSession(str(root/f"model-t{n}.onnx"), opts,
                                              providers=["CPUExecutionProvider"])
                       for n in (32, 64, 128)}
        self.parity = self.verify(root/"reference", manifest["reference"]["positions"])

    def infer(self, positions):
        answers = {}
        for bucket, model in self.models.items():
            matching = [p for p in positions if p[1] == bucket]
            for start in range(0, len(matching), 64):
                batch = matching[start:start+64]
                inputs = [unpack(p) for p in batch]
                values, policies = model.run(["value", "policy"],
                    {k: np.stack([x[k] for x in inputs]) for k in inputs[0]})
                for p, x, v, logits in zip(batch, inputs, values, policies, strict=True):
                    sl = slice(p[3], p[3] + p[4])
                    legal = x["legal"][sl]
                    if not np.isfinite(v) or not np.isfinite(logits[sl][legal]).all():
                        raise ValueError("non-finite teacher output")
                    answers[p] = float(v), np.where(legal, logits[sl], -np.inf)
        if len(answers) != len(set(positions)):
            raise ValueError("unsupported teacher bucket")
        return answers

    def verify(self, root, expected):
        raw = (root/"positions.bin").read_bytes()
        references = []
        at = 4
        for _ in range(int.from_bytes(raw[:4], "little")):
            size = struct.unpack_from("<I", raw, at)[0]
            references.append(raw[at+4:at+4+size])
            at += 4+size
        values = np.fromfile(root/"value.f32", dtype="<f4")
        policies = np.fromfile(root/"policy.f32", dtype="<f4")
        if (at != len(raw) or len(values) != len(references) or not len(values) == expected > 0
                or len(policies) != sum(p[4] for p in references)):
            raise ValueError("incomplete teacher references")
        predictions = self.infer(references)
        offset = 0
        dv = dp = 0.
        for p, value in zip(references, values, strict=True):
            v, logits = predictions[p]
            ref = policies[offset:offset+p[4]]
            offset += p[4]
            mask = np.isfinite(logits)
            dv = max(dv, abs(v-float(value)))
            dp = max(dp, float(np.abs(logits[mask]-ref[mask]).max()))
            if (not np.isfinite(ref[mask]).all() or not np.isfinite(value)
                    or logits.argmax() != np.where(mask, ref, -np.inf).argmax()
                    or dv > 1e-4 or dp > 1e-4):
                raise ValueError(f"teacher parity failure {dv=} {dp=}")
        return {"positions": expected, "max_value_error": dv, "max_logit_error": dp}


def log_probability(logits, choice):
    if not 0 <= choice < len(logits) or not np.isfinite(logits[choice]):
        raise ValueError("illegal teacher path")
    return float(logits[choice] - np.logaddexp.reduce(logits.astype(np.float64)))


def label(game, teacher):
    # Score each whole declaration by its conditional choice probabilities.
    # Shared prefixes are encoded once per game for neural inference.
    unique = {code: bytes.fromhex(code) for sample in game["samples"]
              for path in sample["paths"] for _, code in path}
    predictions = teacher.infer(unique.values())
    for sample in game["samples"]:
        paths = sample.pop("paths")
        scores = [sum(log_probability(predictions[unique[code]][1], i) for i, code in path)
                  for path in paths]
        if len(scores) < 2 or len(scores) != len(sample["rows"]) or not unique:
            raise ValueError("missing plan scores")
        sample["scores"] = scores
        sample["chosen"] = int(np.argmax(scores))
    game["schema"] = train_plans.SCHEMA
    game["teacher"] = "cantrip-tiny"
    game["labelled"] = [sum(s["seat"] == seat for s in game["samples"]) for seat in (0, 1)]
    game["inference_positions"] = len(unique)
    return game


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("bridge", "teacher", "menus", "policy", "output"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--epochs", type=int, default=6)
    args = parser.parse_args()
    if args.epochs < 1:
        parser.error("positive epochs required")
    policy = json.loads(args.policy.read_text())
    if "plans" not in policy:
        parser.error("pass the same standalone coordinated policy that generated the menus")
    teacher = Teacher(args.teacher)
    print(json.dumps(teacher.parity), flush=True)
    args.output.mkdir(parents=True, exist_ok=False)
    data = args.output/"cantrip.jsonl"
    counts = {"games": 0, "inference_positions": 0, "menus": 0, "changes": 0}
    with args.menus.open() as source, data.open("w") as out, subprocess.Popen(
            [args.bridge.resolve(), str(teacher.forest)], stdin=source, stdout=subprocess.PIPE,
            text=True) as bridge:
        for line in bridge.stdout:
            game = label(json.loads(line), teacher)
            counts["games"] += 1
            counts["inference_positions"] += game["inference_positions"]
            counts["menus"] += len(game["samples"])
            counts["changes"] += sum(s["chosen"] != s["prior"] for s in game["samples"])
            print(json.dumps(game, allow_nan=False), file=out)
        if bridge.wait():
            raise RuntimeError("Cantrip failed to encode a menu")
    head = train_plans.fit(data, policy, args.epochs, "cpu", hard_labels=True)
    head["training"]["teacher"] = dict(counts, model="cantrip-tiny", commit=PIN, parity=teacher.parity)
    policy["plans"] = head
    (args.output/"policy.json").write_text(json.dumps(policy, allow_nan=False)+"\n")
    print(json.dumps(head["training"], indent=2))


if __name__ == "__main__":
    main()
