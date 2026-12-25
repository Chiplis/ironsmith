"""Estimate first-seven redraw advantage with paired continuations."""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess

import numpy as np

from diverse import validate_pools
from duels import digest, panel_schedule


def inputs(root, split):
    return root/'london-arena', root/f'{split}.json', root/'ui115.json'


def schedule(root, split, seed, rounds):
    binary, pool, pilot = inputs(root, split)
    decks = json.loads(pool.read_bytes())['decks']
    if any(d['split'] != split for d in decks) or seed % 4 or rounds < 1:
        raise ValueError('invalid split or seed')
    tasks = [[seed + 4*i, pair] for i, (_, pair) in
             enumerate(panel_schedule(decks, seed, rounds))]
    return dict(tasks=tasks, hashes={f.name: digest(f) for f in (binary, pool, pilot)})


def requests(start):
    # Each deck appears on both play and draw. One change per duplicate deal.
    for j in range(4):
        seat = j // 2
        for action in ('v115-keep', 'v115-redraw'):
            bots = ['v115-ui'] * 2
            bots[seat] = action
            yield [start + j, bots]


def collect(root, split, seed, rounds, workers, timeout):
    validate_pools(root)
    binary, pool, pilot = inputs(root, split)
    dest = root/f'seven-{split}-{seed}'
    dest.mkdir(exist_ok=True)
    meta = dict(schedule(root, split, seed, rounds), timeout=timeout, rounds=rounds)
    path = dest/'manifest.json'
    if path.exists() and json.loads(path.read_bytes()) != meta:
        raise ValueError('inputs changed')
    path.write_text(json.dumps(meta))

    def play(task):
        first, pair = task
        file = dest/f'{first}.jsonl'
        if file.exists():
            return
        cmd = [binary, 'head-to-head', pool, *map(str, pair), pilot]
        stdin = ''.join(json.dumps(row)+'\n' for row in requests(first))
        try:
            proc = subprocess.run(cmd, input=stdin, env=dict(os.environ, IRONSMITH_LONDON='1'),
                                  text=True, capture_output=True, timeout=timeout)
            if proc.returncode:
                raise RuntimeError(proc.stderr[-600:])
            lines = proc.stdout.splitlines()
            if len(lines) != 8:
                raise ValueError('partial output without timeout')
        except subprocess.TimeoutExpired as exc:
            lines = (exc.stdout or b'').decode().splitlines()
        games = [json.loads(line) for line in lines]
        usable = len(list(examples(first, pair, games)))
        tmp = file.with_suffix('.tmp')
        tmp.write_text(''.join(line+'\n' for line in lines))
        tmp.replace(file)
        print(first, len(lines), usable, flush=True)

    with ThreadPoolExecutor(workers) as executor:
        list(executor.map(play, meta['tasks']))


def examples(first, pair, games):
    expected = list(requests(first))
    for g, (seed, bots) in zip(games, expected[:len(games)], strict=True):
        if (g['seed'], g['pair'], g['bots']) != (seed, pair, bots):
            raise ValueError('mismatched deal')
    for j in range(len(games)//2):
        a, b = games[2*j:2*j+2]
        if any(g['error'] or g['winner'] not in (0, 1) for g in (a, b)):
            continue
        seat = j//2
        keep, redraw = a['opening'], b['opening']
        if (keep['seat'] != seat or keep['redraw'] or not redraw['redraw'] or
                any(keep[k] != redraw[k] for k in ('hand', 'prior', 'special', 'seat')) or
                keep['mulligans'][seat] != 0 or redraw['mulligans'][seat] not in (1, 2) or
                keep['mulligans'][1-seat] != redraw['mulligans'][1-seat]):
            raise ValueError('unmatched opening')
        hand = keep['hand']
        if len(hand) != 32 or sum(hand[:8]) != 1 or hand[8] != 1-seat:
            raise ValueError('invalid first-seven features')
        x = hand + [1, int(keep['prior']), int(keep['special'] is True), int(keep['special'] is False)]
        yield x, int(b['winner'] == seat) - int(a['winner'] == seat), pair[seat ^ (a['seed'] % 2)]


def load(root, split, seed):
    dest = root/f'seven-{split}-{seed}'
    meta = json.loads((dest/'manifest.json').read_bytes())
    if meta != dict(schedule(root, split, seed, meta['rounds']), timeout=meta['timeout'], rounds=meta['rounds']):
        raise ValueError('wrong split, schedule or runner')
    decks = json.loads((root/f'{split}.json').read_bytes())['decks']
    features, labels, formats, ids = [], [], [], set()
    for first, pair in meta['tasks']:
        games = list(map(json.loads, (dest/f'{first}.jsonl').read_text().splitlines()))
        for x, delta, deck in examples(first, pair, games):
            features.append(x)
            labels.append(delta)
            formats.append(decks[deck]['format'])
            ids.add(deck)
    counts = Counter(formats)
    if len(counts) != 6:
        raise ValueError('missing format')
    w = np.array([1/counts[f] for f in formats])
    x, y = np.asarray(features, dtype=float), np.asarray(labels)
    prior = x[:, 33].astype(bool)
    swings = np.where(prior, -y, y)
    return (x, y, w/w.mean()), dict(pairs=len(y), scheduled=len(meta['tasks'])*4, decks=len(ids),
                                     formats=counts, saved=int((swings < 0).sum()),
                                     missed=int((swings > 0).sum()))


def evaluate(data, coef, margin):
    x, y, w = data
    gain = x @ coef
    prior = x[:, 33].astype(bool)
    action = np.where(abs(gain) <= margin, prior, gain > 0)
    difference = (action.astype(int) - prior.astype(int)) * y
    return dict(changes=int((action != prior).sum()), gained=int((difference > 0).sum()),
                lost=int((difference < 0).sum()), net=int(difference.sum()),
                weighted_gain=float(np.average(difference, weights=w)))


def fit(root, output):
    validate_pools(root)
    train, info = load(root, 'train', 440000000)
    valid, validation = load(root, 'validation', 430000000)
    x, y, w = train
    trials = []
    for penalty in (10, 50, 250, 1250):
        coeff = np.linalg.solve((x.T*w) @ x + penalty*np.eye(x.shape[1]), (x.T*w) @ y)
        for margin in (0., .025, .05, .10):
            trials.append((evaluate(valid, coeff, margin), penalty, margin, coeff))
    scores, penalty, margin, coeff = max(trials, key=lambda t: (t[0]['net'], -t[0]['changes']))
    model = json.loads((root/'ui115.json').read_text())
    if scores['net'] > 0:
        model['london_trial'] = dict(schema='paired-seven-v1', margin=margin, coefficients=coeff.tolist())
    output.write_text(json.dumps(model, allow_nan=False, separators=(',', ':')))
    print(json.dumps(dict(training=info, validation=validation, selected=scores, penalty=penalty,
                          margin=margin, exported='london_trial' in model, sha256=digest(output),
                          trials=[dict(score=s, penalty=p, margin=m) for s,p,m,_ in trials]), indent=2))


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('root', type=Path)
    mode = p.add_mutually_exclusive_group(required=True)
    mode.add_argument('--collect', choices=('train', 'validation'))
    mode.add_argument('--fit', type=Path)
    p.add_argument('--workers', type=int, default=2)
    p.add_argument('--timeout', type=int, default=75)
    args = p.parse_args()
    if args.fit:
        fit(args.root, args.fit)
    else:
        seed, rounds = (440000000, 1) if args.collect == 'train' else (430000000, 5)
        collect(args.root, args.collect, seed, rounds, args.workers, args.timeout)
