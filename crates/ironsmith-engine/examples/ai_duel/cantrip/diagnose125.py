"""Break down held-out agreement by the actual target token and prompt."""

from pathlib import Path
from collections import Counter, defaultdict
import torch, json
from network import restore
from scale125 import WIDTHS, load, records, batch


@torch.inference_mode()
def main():
    layout = json.loads(Path("upstream/ai/encoding.json").read_text())
    slot = next(c["slot"] for c in layout["categorical"] if c["name"] == "tok")
    passed = 1 + layout["toks"].index("Pass")
    nets = {w: restore(f"v125-{w}.pt") for w in WIDTHS}
    stats = {w: defaultdict(Counter) for w in WIDTHS}
    tags = []
    for i in range(48):
        g = load(i)[5]
        if not g["error"]:
            tags.extend(records(g))
    groups = defaultdict(list)
    for r in tags:
        groups[r[0][1]].append(r)
    for length, group in groups.items():
        for j in range(0, len(group), 96):
            block = group[j : j + 96]
            b = batch(block, length)
            labels = b[6].argmax(1).tolist()
            toks = b[2][:, :, slot].tolist()
            for w, net in nets.items():
                pred = net(*b[:6])[1].argmax(1).tolist()
                for k, (_, r, _) in enumerate(block):
                    actual = labels[k]
                    choice = pred[k]
                    family = r["ask"]
                    if family == "Priority":
                        family = "Pass" if toks[k][actual] == passed else "Act"
                    scores = stats[w][family]
                    scores["n"] += 1
                    scores["correct"] += int(choice == actual)
                    scores["passed"] += int(toks[k][choice] == passed)
    for w in WIDTHS:
        print(w, dict(stats[w]["Act"]), dict(stats[w]["Pass"]), flush=True)
        assert sum(v["n"] for v in stats[w].values()) == len(tags)
    Path("agreement.json").write_text(json.dumps(stats, indent=2))


if __name__ == "__main__":
    main()
