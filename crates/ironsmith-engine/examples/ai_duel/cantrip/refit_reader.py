"""Fine-tune the text reader from disjoint pilot, search and ensemble decisions."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import random
import struct

import numpy as np
import torch
from torch.nn.utils.rnn import pad_sequence

from train_diverse import digest, validate_pools
from train_reader import Reader, build, text_features, write


def read(file):
    data = file.read_bytes()
    tag, state = struct.unpack_from('<8sI', data)
    if tag != b'ISREADR1' or state != 224:
        raise ValueError('unexpected reader header')
    model = Reader(state)
    offset = 12
    with torch.no_grad():
        for p in model.parameters():
            weights = np.frombuffer(data, dtype='<f4', count=p.numel(), offset=offset)
            p.copy_(torch.from_numpy(weights.copy()).view_as(p))
            offset += p.numel()*4
    if offset != len(data):
        raise ValueError('unexpected reader size')
    return model


def rows(directory, text_path, limit=None, decisions=False, seen_games=None, search_only=False):
    texts = {name: text_features(name, value)
             for name, value in json.loads(text_path.read_text()).items()}
    manifest = json.loads((directory/'manifest.json').read_text())
    pool = directory.parent / (directory.name.split('-')[0] + '.json')
    if manifest['hashes'][pool.name] != digest(pool):
        raise ValueError('pool mismatch')
    if seen_games is None:
        seen_games = set()
    out, games = [], 0
    for i, pair in enumerate(manifest['tasks'][:limit]):
        with (directory/f'games-{i:04}.jsonl').open() as src:
            for g in map(json.loads, src):
                if g['pair'] != pair or g['error'] or g['winner'] not in (0, 1):
                    raise ValueError('unexpected game')
                if g['seed'] in seen_games:
                    raise ValueError('duplicate game')
                seen_games.add(g['seed'])
                games += 1
                for seat in g['menus']:
                    # A repeated menu after a payment rollback should not
                    # multiply the influence of one failed announcement.
                    seen = set()
                    for m in seat:
                        if search_only and m['t'] != 'ace':
                            continue
                        signature = (m['turn'], m['base'], m['pick'],
                                     tuple((v['o'], v['s'], tuple(v['f'])) for v in m['items']))
                        if signature in seen or len(m['items']) < 2:
                            continue
                        seen.add(signature)
                        items = build([(g['seed'], [m])], texts)
                        if not items:
                            continue
                        r = items[0]
                        if search_only:
                            r['scores'] = dict(m['y'])
                            r['pick'] = m['pick']
                        if decisions:
                            # Include final tactical corrections and verified search results.
                            r['mask'][:] = 1.
                            r['target'][:] = 0.
                            r['target'][m['pick']] = 1.
                            r['weight'] = 1.
                        elif m['t'] == 'pilot':
                            # 'pilot' also includes tactical corrections when
                            # neither learned teacher provided a label.
                            r['target'][:] = 0.
                            r['target'][m['pick']] = 1.
                            r['weight'] = 0.12 if m['pick'] == m['base'] else 0.8
                        out.append(r)
    return out, dict(games=games, menus=len(out), counts=Counter(r['teacher'] for r in out))


def batch(model, group):
    data = torch.from_numpy(np.concatenate([r['x'] for r in group]))
    logits = pad_sequence(model(data).split([len(r['x']) for r in group]),
                          batch_first=True, padding_value=-1e9)
    y, mask = [pad_sequence([torch.from_numpy(r[key]) for r in group], batch_first=True)
               for key in ('target', 'mask')]
    logp = logits.masked_fill(mask == 0, -1e9).log_softmax(dim=1)
    losses = -(y * logp).sum(dim=1)
    weights = torch.tensor([r['weight'] for r in group])
    return losses * weights, weights, logits, y


@torch.no_grad()
def evaluate(model, data):
    changes, correct, possible = 0, 0, 0
    total, count, agree, recall, chances = 0., 0., 0, 0, 0
    for i in range(0, len(data), 128):
        group = data[i:i+128]
        losses, weights, logits, labels = batch(model, group)
        total += losses.sum().item()
        count += weights.sum().item()
        preferred = labels.argmax(dim=1)
        unique = (labels == labels.amax(dim=1, keepdim=True)).sum(dim=1) == 1
        agree += int((logits.argmax(dim=1) == preferred).sum())
        base = torch.tensor([r['base'] for r in group])
        confidence, pick = logits.softmax(dim=1).max(dim=1)
        override = unique & (confidence >= .8) & (pick != base)
        changes += int(override.sum())
        correct += int((override & (pick == preferred)).sum())
        possible += int((unique & (preferred != base)).sum())
        logits[torch.arange(len(group)), base] = -1e9
        meaningful = unique & (preferred != base) & torch.tensor([len(r['x']) >= 4 for r in group])
        chances += int(meaningful.sum())
        recall += int(((logits.topk(2).indices == preferred[:, None]).any(dim=1) & meaningful).sum())
    return dict(loss=total/count, agreement=agree/len(data), proposals_correct=recall,
                confident_changes=changes, changes_correct=correct, teacher_changes=possible,
                proposal_opportunities=chances)


def alternatives(data):
    # At inference the pilot is already in the search. Train the network
    # to rank the remaining legal moves for the two open proposal slots.
    examples = []
    for r in data:
        if len(r['x']) < 4:
            continue
        q = r['target'].copy()
        pilot = r['base']
        # A tie has no preferred move. Argmax would teach menu order.
        if np.count_nonzero(q == q.max()) > 1:
            continue
        override = q.argmax() != pilot
        q[pilot] = 0.
        if q.sum() < 1e-4:
            continue
        mask = r['mask'].copy()
        mask[pilot] = 0.
        if mask.sum() < 2:
            continue
        examples.append(dict(r, target=q/q.sum(), mask=mask,
                             weight=r['weight'] * (1. if override else 0.2)))
    if not examples:
        raise ValueError('no ranked alternatives')
    return examples


def top_two_loss(model, group):
    # Only the second highest competing option can push a preferred
    # move out of both proposal slots. Ignore the pilot's reserved slot.
    _, _, logits, labels = batch(model, group)
    choice = labels.argmax(dim=1, keepdim=True)
    base = torch.tensor([r['base'] for r in group])[:, None]
    preferred = logits.gather(1, choice).flatten()
    competing = logits.scatter(1, torch.cat([choice, base], dim=1), -1e9)
    threshold = competing.topk(2).values[:, 1]
    return torch.nn.functional.softplus(threshold - preferred).mean()


def fit(args):
    torch.set_num_threads(1)
    torch.manual_seed(42)
    rng = random.Random(42)
    model = read(args.base)
    root = args.root
    validate_pools(root)
    seen = set()
    train = []
    info = dict(games=0, menus=0, counts=Counter())
    for seed in args.train:
        menus, counts = rows(root/f'train-{seed}', root/'train-texts.json',
                             args.pairs, args.decisions, seen)
        train.extend(menus)
        for k, count in counts.items():
            info[k] += count
    valid, validation = rows(root/f'validation-{args.validation}', root/'val-texts.json',
                             decisions=args.decisions, seen_games=seen)
    if not train or not valid:
        raise ValueError('missing training or validation decisions')
    if args.decisions:
        for row in train:
            if row['target'].argmax() != row['base']:
                row['weight'] = args.change_weight
    else:
        train = alternatives(train)
    if args.top_two:
        train = [r for r in train if r['weight'] >= .8]
    info['ranking_examples'] = len(train)
    optimizer = torch.optim.AdamW(model.parameters(), lr=args.rate)
    before = best = evaluate(model, valid)
    step, params = 0, {k: v.clone() for k, v in model.state_dict().items()}
    for epoch in range(1, 16):
        rng.shuffle(train)
        for i in range(0, len(train), 128):
            optimizer.zero_grad()
            group = train[i:i+128]
            if args.top_two:
                loss = top_two_loss(model, group)
            else:
                losses, weights, _, _ = batch(model, group)
                loss = losses.sum()/weights.sum()
            loss.backward()
            torch.nn.utils.clip_grad_norm_(model.parameters(), 1.)
            optimizer.step()
        ev = evaluate(model, valid)
        def quality(result):
            if args.decisions:
                return -result['loss']
            return result['proposals_correct'], -result['loss']

        if quality(ev) > quality(best):
            step, best = epoch, ev
            params = {k: v.clone() for k, v in model.state_dict().items()}
        elif epoch - step >= 3:
            break
    model.load_state_dict(params)
    write(args.output, model, 224)
    print(json.dumps(dict(train=info, validation=validation, epoch=step,
                          before=before, after=evaluate(read(args.output), valid),
                          sha256=hashlib.sha256(args.output.read_bytes()).hexdigest()), indent=2))


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('root', type=Path)
    p.add_argument('base', type=Path)
    p.add_argument('output', type=Path)
    mode = p.add_mutually_exclusive_group()
    mode.add_argument('--top-two', action='store_true')
    mode.add_argument('--decisions', action='store_true',
                      help='learn the actual final choice across all multi-option menus')
    p.add_argument('--change-weight', type=float, default=1.)
    p.add_argument('--rate', type=float, default=0.0001)
    p.add_argument('--train', type=int, nargs='+', default=[320000000])
    p.add_argument('--validation', type=int, default=310000000)
    p.add_argument('--pairs', type=int)
    args = p.parse_args()
    if not np.isfinite(args.change_weight) or args.change_weight <= 0 or (
            args.change_weight != 1. and not args.decisions):
        p.error('use a positive change weight with --decisions')
    fit(args)
