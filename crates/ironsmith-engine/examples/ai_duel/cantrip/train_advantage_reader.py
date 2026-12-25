"""Distill relative values of actions simulated in the same sampled world."""
import argparse
import copy
import json
from pathlib import Path

import numpy as np
import torch
import torch.nn.functional as F

from refit_reader import read, rows
from train_diverse import digest, validate_pools
from train_reader import write


def pack(data):
    # Compare every scored alternative to the pilot in the same search.
    # No target is inferred for legal actions that were never simulated.
    features, pairs, gaps, weights = [], [], [], []
    offset = 0
    for r in data:
        base, scores = r['base'], r['scores']
        if base not in scores or len(scores) < 2:
            continue
        for alternative, score in scores.items():
            if alternative != base:
                pairs.append([offset + base, offset + alternative])
                gaps.append(score - scores[base])
                weights.append(1 / (len(scores) - 1))
        features.append(r['x'])
        offset += len(r['x'])
    if not pairs:
        raise ValueError('no comparable moves')
    return (torch.from_numpy(np.concatenate(features)), torch.tensor(pairs),
            torch.tensor(gaps, dtype=torch.float32), torch.tensor(weights))


def ranking_loss(predictions, gaps, weights):
    # One unit of weight per unit of potential regret. Exact ties have no
    # directional information. Retain a small calibration penalty on them.
    costs = gaps.abs().clamp(max=.2) / .04
    errors = F.softplus(-gaps.sign() * predictions) * costs + .02 * predictions.square()
    return (errors * weights).sum() / weights.sum()


def objective(predictions, gaps, weights):
    # Large terminal swings from one sampled hand can dominate the loss.
    # Cap their influence at 20 percentage points. One logit = 4 points.
    errors = F.smooth_l1_loss(predictions, gaps.clamp(-.2, .2) / .04,
                              beta=1., reduction='none')
    return (errors * weights).sum() / weights.sum()


@torch.no_grad()
def evaluate(model, data, criterion=objective, fallback=False):
    if fallback:
        data = [r for r in data if r['base'] == r['pick']]
    x, pairs, gaps, weights = pack(data)
    logits = torch.cat([model(part) for part in x.split(2048)])
    loss = criterion(logits[pairs[:, 1]] - logits[pairs[:, 0]], gaps, weights)
    results = {}
    groups = logits.split([len(r['x']) for r in data])
    for threshold in (.5, .6, .7, .8):
        gains = []
        unscored = 0
        for r, values in zip(data, groups, strict=True):
            choice = int(values.argmax())
            if choice == r['base'] or values.softmax(0)[choice] < threshold:
                continue
            scores = r['scores']
            if choice not in scores:
                unscored += 1
                continue
            gains.append(scores[choice] - scores[r['base']])
        results[str(threshold)] = dict(changes=len(gains), unscored=unscored,
                                       positive=sum(v > 0 for v in gains),
                                       negative=sum(v < 0 for v in gains),
                                       total_delta=round(sum(gains), 5))
    return dict(loss=float(loss), menus=len(data), pairs=len(gaps), thresholds=results)


def collect(root, split, seeds, seen):
    texts = root / ('train-texts.json' if split == 'train' else 'val-texts.json')
    data = []
    for seed in seeds:
        shard, _ = rows(root/f'{split}-{seed}', texts, seen_games=seen, search_only=True)
        data.extend(r for r in shard if r['base'] in r['scores'] and len(r['scores']) >= 2)
    return data


def fit(args):
    torch.set_num_threads(1)
    torch.manual_seed(42)
    validate_pools(args.root)
    seen = set()
    data = collect(args.root, 'train', args.train, seen)
    train_games = len(seen)
    valid = collect(args.root, 'validation', args.validation, seen)
    model = read(args.base)
    criterion = ranking_loss if args.rank else objective
    before = evaluate(model, valid, criterion)
    x, pairs, gaps, weights = pack(data)
    with torch.no_grad():
        model.net[-1].weight.mul_(.1)
        model.net[-1].bias.zero_()
    opt = torch.optim.AdamW(model.parameters(), lr=.0004)
    best, step = float('inf'), 0
    for epoch in range(1, 31):
        for idx in torch.randperm(len(gaps)).split(256):
            opt.zero_grad()
            scores = model(x[pairs[idx]])
            loss = criterion(scores[:, 1] - scores[:, 0], gaps[idx], weights[idx])
            loss.backward()
            torch.nn.utils.clip_grad_norm_(model.parameters(), 1.)
            opt.step()
        value = evaluate(model, valid, criterion)['loss']
        if value < best - 1e-5:
            best, step, state = value, epoch, copy.deepcopy(model.state_dict())
        elif epoch - step >= 5:
            break
    model.load_state_dict(state)
    write(args.output, model, 224)
    print(json.dumps(dict(train_games=train_games, validation_games=len(seen)-train_games,
                          menus=len(data), pairs=len(pairs), epoch=step, before=before,
                          after=evaluate(read(args.output), valid, criterion),
                          base=digest(args.base), output=digest(args.output)), indent=2))


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('root', type=Path)
    p.add_argument('base', type=Path)
    p.add_argument('output', type=Path)
    p.add_argument('--check', action='store_true',
                   help='score saved reader on validation menus where search kept the pilot')
    p.add_argument('--rank', action='store_true')
    p.add_argument('--train', type=int, nargs='+', default=[320000000, 350000000])
    p.add_argument('--validation', type=int, nargs='+', default=[310000000])
    args = p.parse_args()
    if args.check:
        torch.set_num_threads(1)
        validate_pools(args.root)
        valid = collect(args.root, 'validation', args.validation, set())
        print(json.dumps({str(path): evaluate(read(path), valid, fallback=True)
                          for path in [args.base, args.output]}, indent=2))
    else:
        fit(args)
