"""Fine-tune the shipped position and race networks on format-balanced self-play."""
import argparse
from collections import Counter, defaultdict
import hashlib
import sys
import json
from pathlib import Path

import torch
from torch.nn import functional as F

from train_guide_value import evaluate, read, write

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from spellbench.diverse import validate_pools


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def comparison_indices(groups):
    """Contrast only the same matchup, seat, starting deck and turn."""
    return torch.tensor([(win, loss) for losses, wins in groups.values()
                         for win in wins for loss in losses], dtype=torch.long).reshape(-1, 2)


def td_targets(rows, predictions, decay):
    """Bootstrap only from the next available turn for this seat in the same game."""
    future = {}
    targets = []
    for row, probability in reversed(list(zip(rows, predictions, strict=True))):
        seat = row['seat']
        target = future.get(seat, row['y'])
        targets.append(target)
        future[seat] = (1 - decay) * probability + decay * target
    return targets[::-1]


def samples(root, split, seeds, limit=None, matched=False, teacher=None, decay=.8, paired_views=False):
    pool = root / f'{split}.json'
    decks = json.loads(pool.read_text())['decks']
    blocks, outcomes, formats, sizes = [], [], [], []
    used, seen = set(), set()
    trajectories = []
    groups = defaultdict(lambda: [[], []])
    for seed in seeds:
        directory = root / f'{split}-{seed}'
        meta = json.loads((directory / 'manifest.json').read_text())
        if digest(pool) != meta['hashes'][pool.name]:
            raise ValueError('pool mismatch')
        for i, pair in enumerate(meta['tasks'][:limit]):
            with (directory / f'games-{i:04}.jsonl').open() as shard:
                for line in shard:
                    g = json.loads(line)
                    if g['error'] or g['winner'] not in (0, 1) or not g['samples']:
                        raise ValueError('invalid result')
                    if g['seed'] in seen or g['pair'] != pair:
                        raise ValueError('duplicate seed or mismatched decks')
                    if paired_views:
                        rows = g['samples']
                        if len(rows) % 2 or any(
                            (a['seat'], b['seat']) != (0, 1) or a['turn'] != b['turn']
                            for a, b in zip(rows[::2], rows[1::2])
                        ):
                            raise ValueError('unmatched seat observations')
                    seen.add(g['seed'])
                    used.update(pair)
                    formats.append(decks[pair[0]]['format'])
                    sizes.append(len(g['samples']))
                    if teacher:
                        trajectories.append([dict(seat=s['seat'], y=s['y']) for s in g['samples']])
                    for s in g['samples']:
                        if s['y'] != int(s['seat'] == g['winner']):
                            raise ValueError('label perspective mismatch')
                        if matched:
                            # The native runner swaps deck order for odd seeds.
                            key = (*pair, g['seed'] % 2, s['seat'], s['turn'])
                            groups[key][int(s['y'])].append(len(blocks))
                        blocks.append(s['x'])
                        outcomes.append(s['y'])
    counts = Counter(formats)
    if len(counts) != 6:
        raise ValueError('incomplete format coverage')
    # Each format contributes equally. Within a format, a long control
    # game has the same weight as a short aggro game.
    weights = torch.repeat_interleave(
        torch.tensor([1. / (counts[f] * n) for f, n in zip(formats, sizes)]),
        torch.tensor(sizes))
    x, y = torch.tensor(blocks), torch.tensor(outcomes, dtype=torch.float32)
    if x.shape != (len(y), 224) or not torch.isfinite(x).all():
        raise ValueError('bad feature tensor')
    info = dict(games=len(sizes), positions=len(y), decks=len(used), formats=counts)
    if teacher:
        if split != 'train' or not 0 <= decay <= 1:
            raise ValueError('invalid training target')
        with torch.no_grad():
            probs = probabilities(teacher, x).tolist()
        targets = []
        for rows in trajectories:
            start = len(targets)
            targets.extend(td_targets(rows, probs[start:start+len(rows)], decay))
        y = torch.tensor(targets, dtype=torch.float32)
    data = (x, y, weights / weights.mean())
    if matched:
        comparisons = comparison_indices(groups)
        if not len(comparisons):
            raise ValueError('no matched wins and losses')
        info['comparisons'] = len(comparisons)
        data += (comparisons,)
    return data, info


def loss(head, data):
    x, y, weights = data[:3]
    logits = head(x)
    result = F.binary_cross_entropy_with_logits(logits, y, weight=weights)
    if len(data) == 4:
        win, lose = data[3].T
        result += F.softplus(logits[lose] - logits[win]).mean()
    return result


def train(head, data, validation, rate, epochs):
    optimizer = torch.optim.AdamW(head.parameters(), lr=rate, weight_decay=1e-4)
    x, y, weights = data[:3]
    with torch.no_grad():
        best, params, step = float(loss(head, validation)), head.flat(), 0
    for epoch in range(1, epochs + 1):
        for idx in torch.randperm(len(x)).split(512):
            optimizer.zero_grad()
            objective = loss(head, (x[idx], y[idx], weights[idx]))
            if len(data) == 4:
                pairs = data[3]
                win, lose = pairs[torch.randint(len(pairs), (128,))].T
                objective += F.softplus(head(x[lose]) - head(x[win])).mean()
            objective.backward()
            torch.nn.utils.clip_grad_norm_(head.parameters(), 1.)
            optimizer.step()
        with torch.no_grad():
            score = float(loss(head, validation))
        if score < best - 1e-5:
            best, params, step = score, head.flat(), epoch
        elif epoch - step >= 5:
            break
    head.load_flat(params.numpy())
    return step


def probabilities(heads, x):
    return sum(h(x).sigmoid() * (0.65 / 4 if i < 4 else 0.35 / 3)
               for i, h in enumerate(heads))


@torch.no_grad()
def metrics(heads, data):
    x, y, w = data[:3]
    m = evaluate(heads, x, y)
    prob = probabilities(heads, x)
    m['balanced_log_loss'] = float(F.binary_cross_entropy(prob.clamp(1e-5, 1-1e-5), y, weight=w))
    if len(data) == 4:
        win, lose = data[3].T
        m['pair_accuracy'] = float((prob[win] > prob[lose]).float().mean())
    return m


def fit(args):
    torch.set_num_threads(1)
    torch.manual_seed(args.seed)
    validate_pools(args.root)
    teacher = read(args.teacher)[0] if args.teacher else None
    data, train_info = samples(args.root, 'train', args.train, args.pairs, args.matched,
                               teacher, args.decay)
    if teacher:
        train_info.update(teacher=digest(args.teacher), decay=args.decay)
    validation, valid_info = samples(args.root, 'validation', args.validation, matched=args.matched)
    heads, roles = read(args.base)
    before = metrics(heads, validation)
    steps = [train(h, data, validation, args.rate, args.epochs) for h in heads]
    write(args.output, heads, roles)
    saved, _ = read(args.output)
    result = dict(training=train_info, validation=valid_info, best_epochs=steps,
                  before=before, after=metrics(saved, validation), seed=args.seed,
                  rate=args.rate, pairs=args.pairs, base=digest(args.base), output=digest(args.output))
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('root', type=Path)
    p.add_argument('base', type=Path)
    p.add_argument('output', type=Path)
    p.add_argument('--train', type=int, nargs='+', default=[240000000])
    p.add_argument('--validation', type=int, nargs='+', default=[250000000])
    p.add_argument('--rate', type=float, default=0.0002)
    p.add_argument('--seed', type=int, default=42)
    p.add_argument('--teacher', type=Path, help='bootstrap from this frozen guide')
    p.add_argument('--decay', type=float, default=.8, help='TD lambda, 1 uses only final outcomes')
    p.add_argument('--matched', action='store_true', help='add matched win/loss ranking loss')
    p.add_argument('--pairs', type=int, help='use a fixed prefix of the training schedule')
    p.add_argument('--epochs', type=int, default=25)
    fit(p.parse_args())
