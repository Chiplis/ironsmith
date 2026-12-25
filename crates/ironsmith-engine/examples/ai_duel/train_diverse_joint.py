"""Refit the UI joint spell heads on matched continuations, keeping the value net frozen."""
from argparse import Namespace
from collections import Counter
from copy import deepcopy
import json
from pathlib import Path
import sys

import torch
from torch.nn import functional as F

from train_joint import Joint, artifact, menus, roots
from train_transformer import restore

sys.path.insert(0, str(Path(__file__).parent/'spellbench'))
from joint_trials import schedule
from diverse import validate_pools
from duels import digest


def examples(root):
    validate_pools(root)
    folder = root/'joint-trials'
    tasks, hashes = json.loads((folder/'manifest.json').read_bytes())
    expected = list(schedule(json.loads((root/'train.json').read_bytes())['decks']))
    if tasks != list(map(list, expected)) or any(
        digest(root/name) != hashes[name] for name in ('ui115.json', 'train.json')
    ):
        raise ValueError('changed schedule or inputs')
    parts = [[], []]
    for seed, _, fmt, valid in tasks:
        path = folder/f'{seed}.json'
        if not path.exists():
            continue
        games = json.loads(path.read_bytes())
        if [g['seed'] for g in games] != [seed, seed+1]:
            raise ValueError('wrong seeds')
        for g in games:
            items = roots(dict(g, probe=0, positions=[], choices=g['menus']))
            for c, item in zip(g['menus'], items, strict=True):
                spells = [a for a in item[1] if a[10]]
                if c['visits'] != [3]*len(item[1]) or item[1][:len(spells)] != spells:
                    raise ValueError('unmatched trials')
                if len(set(map(tuple, spells))) >= 2:
                    parts[valid].append((fmt, item))
    return parts


@torch.no_grad()
def batch(net, part):
    formats, items = zip(*part)
    counts = Counter(formats)
    print(len(items), counts)
    obs, a, _, q, *_ = menus(items)
    mask = a[:, :, 10].bool()
    weight = torch.tensor([1.0 / counts[f] for f in formats])
    weight /= weight.mean()
    return net.representation(*obs), a, q, mask, weight


def losses(net, data):
    h, a, q, mask, weight = data
    _, policy, logits, _ = net.heads(h, a)
    target = (q / 0.06).masked_fill(~mask, -1e6).softmax(1)
    ce = -(target * policy.masked_fill(~mask, -1e6).log_softmax(1)).sum(1)
    error = (logits.sigmoid() - q) * mask
    n = mask.sum(1)
    relative = (error - error.sum(1, keepdim=True) / n[:, None]) * mask
    loss = ce + (40 * relative.square() + 2 * error.square()).sum(1) / n
    return (weight * loss).mean()


@torch.no_grad()
def report(net, data):
    h, a, q, mask, weight = data
    _, p, z, _ = net.heads(h, a)
    # Measure ranking in isolation, with the first spell as fallback.
    top, ids = p.masked_fill(~mask, -1e6).topk(2)
    v, idx = z.sigmoid().masked_fill(~mask, -1e6).topk(2)
    clear = ((top[:, 0] > top[:, 1] + .10) & (v[:, 0] > v[:, 1] + .01)
             & (ids[:, 0] == idx[:, 0]))
    pick = torch.where(clear, ids[:, 0], 0)
    gap = q.masked_fill(~mask, -1).amax(1) - q.gather(1, pick[:, None]).flatten()
    return float(losses(net, data)), float((weight * gap).mean()), int((pick != 0).sum())


def train(root, destination):
    torch.manual_seed(54)
    torch.set_num_threads(1)
    base = json.loads((root/'ui115.json').read_bytes())
    q = base['planner']
    net = restore(Joint(relative=True), q['value'] + q['joint'])
    train_part, valid_part = examples(root)
    training, validation = batch(net, train_part), batch(net, valid_part)
    opt = torch.optim.AdamW([param for layer in (net.action, net.combine, net.policy, net.q)
                             for param in layer.parameters()], lr=.001)
    best = report(net, validation)
    print('epoch, validation loss, mean regret, changes')
    print(0, best)
    selected, epoch = deepcopy(net), 0
    for e in range(1, 31):
        for ids in torch.randperm(len(train_part)).split(64):
            opt.zero_grad()
            loss = losses(net, tuple(t[ids] for t in training))
            loss.backward()
            opt.step()
        score = report(net, validation)
        print(e, score)
        if score[0] < best[0]:
            best, selected, epoch = score, deepcopy(net), e
    if not epoch:
        raise ValueError('no validation improvement')
    print('selected', epoch, best)
    args = Namespace(simulations=0, blend=q['blend'], selective=False, compare=False, variable=True)
    with torch.no_grad():
        model = artifact(base, selected, [item for _, item in train_part], args)
    destination.write_text(json.dumps(model, separators=(',', ':'), allow_nan=False))


if __name__ == '__main__':
    train(*map(Path, sys.argv[1:]))
