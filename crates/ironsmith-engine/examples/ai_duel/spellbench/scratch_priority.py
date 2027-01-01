"""Fit cast-versus-pass decisions using only self-play terminal outcomes."""
import argparse, gzip, json, os
from pathlib import Path

import numpy as np
import torch
from scratch import atomic, digest, encode, pack, read, actor
from scratch_london import London
from scratch_pairs import fingerprint
from scratch_effect import oriented, fit
from scratch_timing import context


def board(ids, x):
    zone = ids[:,:,0]
    creature = (zone == 2) & (x[:,:,35] > 0)
    features = [context(ids,x)]
    for side in (26,27):
        active = creature & (x[:,:,side] > 0)
        features.extend([
            (~active.any(1)).float()[:,None],
            (x[:,:,42] * active).amax(1,keepdim=True)*2,
            (x[:,:,43] * active).amax(1,keepdim=True)*2,
            (active & (x[:,:,59] > 0)).any(1,keepdim=True).float(),
            ((zone==3) & (x[:,:,side]>0)).any(1,keepdim=True).float()
        ])
    return torch.cat(features,1)


class PriorityLondon(London):
    def __init__(self,width):
        super().__init__(width)
        self.register_buffer("priority_coef",torch.zeros(256,25))

    def forward(self, ids, x, phase):
        logits, val = super().forward(ids,x,phase)
        act = ids[:,:,0]==6
        passing = act & (x[:,:,0]>0)
        spell = act & ((x[:,:,4]+x[:,:,5])>0) & (x[:,:,35]==0)
        w = self.priority_coef[ids[:,:,1]]
        score = w[:,:,0] + (w[:,:,1:] * board(ids,x)[:,None,:]).sum(2)
        return apply_choice(logits, passing, spell, score), val


def apply_choice(logits, passing, spell, score):
    # Compare only pairs observed under the greedy parent. Preserve the
    # parent's ranking on other menus and on low-confidence comparisons.
    peak,k = logits.max(1,keepdim=True)
    start_pass = passing.gather(1,k)
    hold = passing & (spell & (score < -0.5)).gather(1,k)
    cast = start_pass & spell & (score > 0.5)
    return torch.where(cast,peak+score,torch.where(hold,peak+1.,logits))


def train(source, folder, dest, rounds):
    cfg = json.loads((folder/"config.json").read_text())
    path = source/"effect.pt"
    assert cfg["parent"] == digest(path) and cfg["casts"]=="priority"
    ck = read(path)
    cards = ck["state"]["cards"]
    records = []
    errors = 0
    for i in range(rounds):
        with gzip.open(folder/f"{i:04}.json.gz") as f:
            part = json.load(f)
        errors += len(part["errors"])
        records.extend(part["records"])
    features,original = [],[]
    for i in range(0,len(records),128):
        chunk = records[i:i+128]
        rows = [encode(r["obs"],r["hist"],cards) for r in chunk]
        ids,x,_ = pack(rows,"cpu")
        features.append(board(ids,x).numpy())
        for r,row in zip(chunk,rows):
            assert fingerprint(row)==r["hash"]
            a,b = [row[3]+r[k] for k in ("original","alternate")]
            was_pass = bool(row[1][a,0])
            original.append(not was_pass)
            if not was_pass:
                a,b=b,a
            assert row[1][a,0] and (row[1][b,4] or row[1][b,5])
            assert row[0][b,1] == cards[r["kind"]] and not row[1][b,35]
    X = np.vstack(features)
    original = np.array(original)
    y = np.array([oriented(r) for r in records]) * np.where(original,-1,1)
    held = np.array([((r["seed"]-cfg["base"])//128)%5==0 for r in records])
    names = np.array([r["kind"] for r in records])
    weights = torch.zeros(256,X.shape[1]+1)
    stats = {}
    for name in sorted(set(names)):
        use = names==name
        tr = use & ~held & (y!=0)
        test = use & held & (y!=0)
        if tr.sum() >= 12:
            weights[cards[name]] = torch.tensor(fit(X[tr],y[tr],3.))
        w = weights[cards[name]].numpy()
        score = X@w[1:] + w[0]
        flip = np.where(original,score < -0.5,score > 0.5)
        good = (score>0)==(y>0)
        stats[str(name)] = [int(z.sum()) for z in
            (tr,test,test&flip&good,test&flip&~good,held&use&flip)]
    summary = dict(config=cfg,rounds=rounds,errors=errors,alternatives=len(records),
                   heldout="round mod 5 equals zero",
                   fields=["train_changed","test_changed","gained","lost","switched"],
                   totals=np.sum(list(stats.values()),axis=0).tolist(),per_spell=stats)
    print(json.dumps(summary))
    ck["model"]["priority_coef"] = weights
    ck["priority_fit"] = summary
    dest.mkdir(exist_ok=False)
    for name in ("actor","pool.json","pilot.json","0.pt","validation.jsonl.gz"):
        os.link(source/name,dest/name)
    (dest/"matched").mkdir()
    os.link(path,dest/"matched/effect.pt")
    atomic(dest/"config.json",summary)
    atomic(dest/"effect.pt",ck)
    os.link(dest/"effect.pt",dest/"latest.pt")
    actor(dest/"effect.pt")


if __name__=="__main__":
    torch.set_num_threads(1)
    p = argparse.ArgumentParser()
    for name in ("source","folder","dest"):
        p.add_argument(name,type=Path)
    p.add_argument("--rounds",type=int,required=True)
    train(**vars(p.parse_args()))
