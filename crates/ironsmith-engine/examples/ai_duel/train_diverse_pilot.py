"""Fit the direct pilot to verified alternate continuations from disjoint deck pools."""
import argparse
from collections import Counter
from copy import deepcopy
import hashlib
import json
from pathlib import Path

import torch

import train_strategy as strategy
from spellbench.diverse import validate_pools
from train_catalog import verified, score, SCHEMA, WIDTH, KINDS
from train_combat import warm, export


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def records(root, split, seed, limit=None, prompts=False):
    directory = root/f'trials-{split}-{seed}'
    manifest = json.loads((directory/'manifest.json').read_bytes())
    if manifest.get('mode', 'strategy') != ('catalog' if prompts else 'strategy'):
        raise ValueError('wrong trial mode')
    pool = root/f'{split}.json'
    for path in (pool, root/'ui115.json', root/'frozen'):
        if manifest['hashes'][path.name] != digest(path):
            raise ValueError('trial input mismatch')
    decks = json.loads(pool.read_bytes())['decks']
    counts, formats, used, seen = Counter(), Counter(), set(), set()
    games = []
    for s, pair in manifest['schedule'][:limit]:
        if s in seen or len(set(pair)) != 2 or any(
                decks[i]['split'] != split or decks[i]['format'] != decks[pair[0]]['format']
                for i in pair):
            raise ValueError('invalid trial schedule')
        seen.add(s)
        data = list(strategy.load_games([directory/f'{s}.jsonl']))
        if not data or data[0]['error'] or data[0]['winner'] not in (0, 1):
            counts['missing_base'] += 1
            continue
        base, *branches = data
        if (base['probe'] or (not prompts and any(m['alt'] for m in base['menus'])) or
                len(set(g['probe'] for g in data)) != len(data) or
                any(g['pair'] != pair or g['seed'] != s or g['seat'] != 2 or
                    (not prompts and g.get('strategy') != 1) for g in data)):
            raise ValueError('corrupted trial identity')
        examples = []
        for g in branches:
            if g['error'] or g['winner'] not in (0, 1):
                counts['missing_branch'] += 1
                continue
            if not verified(base, g) or (not prompts and sum(m['alt'] for m in g['menus']) != 1):
                raise ValueError('intervention did not reproduce exactly once')
            menu = base['menus'][g['probe'] - 1]
            t = menu['turn']
            if not prompts and ([x for x in base['boards'] if x[0] < t] !=
                                [x for x in g['boards'] if x[0] < t]):
                raise ValueError('different board prefix')
            examples.append((menu, g))
            counts[menu['kind']] += 1
            if base['winner'] != g['winner']:
                counts['rescued' if g['winner'] == menu['p'] else 'lost'] += 1
        used.update(pair)
        formats[decks[pair[0]]['format']] += 1
        games.append((False, base, examples))
    return games, dict(counts, deals=len(games), decks=len(used), formats=formats)


def prompt_data(games):
    rows, labels = [], []
    for _, base, examples in games:
        for menu, branch in examples:
            row = menu['row']
            if len(row) != WIDTH or row[KINDS.index(menu['kind'])] != 1:
                raise ValueError('invalid prompt features')
            rows.append(row)
            # Orient the label toward the second answer even when the
            # original pilot had already selected that answer.
            labels.append(score(base, branch, menu) * (-1 if menu['alt'] else 1))
    x, y = torch.tensor(rows, dtype=torch.float32), torch.tensor(labels, dtype=torch.float32)
    if not len(y) or not torch.isfinite(x).all() or x.abs().max() > 4:
        raise ValueError('bad prompt data')
    return x, y


def train_prompts(root, pilot, limit=None, terminal_first=False):
    training, a = records(root, 'train', 400000000, limit, prompts=True)
    validation, b = records(root, 'validation', 410000000, prompts=True)
    if len(a['formats']) != 6 or len(b['formats']) != 6:
        raise ValueError('missing format')
    x, y = prompt_data(training)
    vx, vy = prompt_data(validation)
    head = pilot['prompts']
    model = warm(head, SCHEMA, WIDTH, WIDTH)
    initial = model(x).flatten().detach()
    optimizer = torch.optim.AdamW(model.parameters(), lr=.002)
    def loss(pred, target):
        w = target.abs()
        return (torch.nn.functional.softplus(-pred * target.sign()) * w).sum() / w.sum().clamp_min(1)
    best, best_epoch, curve = None, 0, {}
    for epoch in range(73):
        if epoch:
            optimizer.zero_grad()
            pred = model(x).flatten()
            err = loss(pred, y) + .25 * torch.nn.functional.smooth_l1_loss(pred, initial)
            err.backward()
            optimizer.step()
        if epoch in (0, *strategy.STEPS):
            with torch.no_grad():
                pred = model(vx).flatten()
                value = float(loss(pred, vy))
                # Score terminal reversals separately. Several branches can
                # come from one deal, so these counts are not match wins.
                correct = ((pred > 0) == (vy > 0)) & (vy.abs() == 1)
                if epoch == 0:
                    previous = correct
                curve[epoch] = dict(loss=value, terminal_correct=int(correct.sum()),
                                    gained=int((correct & ~previous).sum()),
                                    lost=int((previous & ~correct).sum()))
                key = (-int(correct.sum()), value) if terminal_first else (value,)
                if best is None or key < best:
                    best, best_epoch, state = key, epoch, deepcopy(model.state_dict())
    report = dict(training=a, validation=b, epoch=best_epoch, curve=curve,
                  terminal_first=terminal_first)
    if best_epoch:
        model.load_state_dict(state)
        head.update(export(model, x, SCHEMA, report))
    return report


def fit(root, output, limit=None, prompts=False, terminal_first=False):
    torch.set_num_threads(1)
    torch.manual_seed(42)
    validate_pools(root)
    training, train_info = records(root, 'train', 380000000, limit)
    validation, val_info = records(root, 'validation', 390000000)
    if len(val_info['formats']) != 6 or len(train_info['formats']) != 6:
        raise ValueError('missing format')
    old = json.loads((root/'ui115.json').read_bytes())
    train = strategy.tensors(training)
    valid = strategy.tensors(validation)
    _, curve = strategy.fit(old, train, max(strategy.STEPS), valid)
    def loss(step):
        scores = curve[step]
        return scores['board_log_loss'] + .22 * sum(
            scores[k]['ranking_loss'] for k in ('priority', 'attack'))
    epoch = min(curve, key=loss)
    result = dict(training=train_info, validation=val_info, epoch=epoch,
                  curve=curve, base=digest(root/'ui115.json'))
    if epoch:
        net, _ = strategy.fit(old, train, epoch)
        out = strategy.export_pilot(old, net, train, epoch, result)
    else:
        out = old
    prompts = prompts or terminal_first
    if prompts:
        result['prompts'] = train_prompts(root, out, limit, terminal_first)
    if epoch or (prompts and result['prompts']['epoch']):
        output.write_text(json.dumps(out, allow_nan=False, separators=(',', ':')))
    else:
        output.write_bytes((root/'ui115.json').read_bytes())
    result['output'] = digest(output)
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--prompts', action='store_true')
    parser.add_argument('--terminal-first', action='store_true',
                        help='select prompt head by decisive pairs first, then validation loss')
    parser.add_argument('--limit', type=int)
    fit(**vars(parser.parse_args()))
