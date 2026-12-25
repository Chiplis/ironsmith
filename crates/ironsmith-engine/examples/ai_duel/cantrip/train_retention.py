"""Learn per-copy rates for sampling unknown opposing hands without replacement."""
import argparse
from collections import Counter
from functools import lru_cache
import json
from pathlib import Path
import sys

import numpy as np
from scipy.optimize import minimize
from scipy.special import gammaln

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from spellbench.diverse import FORMATS, validate_pools
from spellbench.duels import digest


def rows(root, split, seed):
    pool = root / f'{split}.json'
    decks = json.loads(pool.read_bytes())['decks']
    dest = root / f'{split}-{seed}'
    meta = json.loads((dest/'manifest.json').read_bytes())
    hashes = {p.name:digest(p) for p in (pool, root/'ui115.json', root/'hand-arena')}
    if (not meta['hand_samples'] or meta['seed'] != seed or meta['hashes'] != hashes
            or meta['policy'] != 'v115-ui' or any(d['split'] != split for d in decks)):
        raise ValueError('sampler input mismatch')
    seen = set()
    for i, pair in enumerate(meta['tasks']):
        start = seed + i*meta['games']
        for g in map(json.loads, (dest/f'games-{i:04}.jsonl').read_text().splitlines()):
            s = g['seed']
            if (g['pair'] != pair or g['bots'] != [meta['policy']]*2 or g['error']
                    or g['winner'] not in (0, 1) or s in seen or not start <= s < start+meta['games']
                    or decks[pair[0]]['format'] != decks[pair[1]]['format']):
                raise ValueError('invalid game')
            seen.add(s)
            for context, options in g['hands']:
                yield s, pair, decks[pair[0]]['format'], context, options


class Dataset:
    def __init__(self, records):
        games, decks, contexts, features, copies, labels, fmts, starts = [], set(), [], [], [], [], [], []
        skipped = 0
        for game, pair, fmt, gate, options in records:
            n = sum(k for _, k, _ in options)
            if not n or n > 12:
                skipped += 1
                continue
            starts.append(len(features))
            contexts.append(gate)
            games.append(game)
            decks.update(pair)
            fmts.append(fmt)
            for available, held, x in options:
                if not 0 <= held <= available or available < 1:
                    raise ValueError('invalid copy counts')
                features.append(x)
                copies.append(available)
                labels.append(held)
        if set(fmts) != set(FORMATS):
            raise ValueError('missing formats')
        self.starts = np.array(starts)
        self.ends = np.r_[self.starts[1:], len(features)]
        self.g = np.asarray(contexts, float)
        self.f = np.asarray(features, float)
        self.pool = np.array(copies)
        self.hand = np.array(labels)
        self.owner = np.repeat(np.arange(len(starts)), self.ends-self.starts)
        self.sizes = self.total(self.hand)
        self.fmt = np.array(fmts)
        if (self.g.shape != (len(starts), 8) or self.f.shape != (len(features), 16)
                or not np.isfinite(self.g).all() or not np.isfinite(self.f).all()):
            raise ValueError('invalid features')
        lengths = Counter(games)
        counts = Counter(dict(zip(games, fmts)).values())
        self.w = np.array([len(lengths)/(6*counts[f]*lengths[s]) for f,s in zip(fmts, games)])
        self.info = dict(hands=len(starts), skipped=skipped, games=len(lengths), decks=len(decks),
                         formats=counts)

    def total(self, values):
        return np.add.reduceat(values, self.starts)

    def logits(self, w):
        return np.einsum('ij,ij->i', self.f, (self.g @ w.reshape(8,16))[self.owner])

    def objective(self, theta, remaining, targets, penalty):
        raw = self.logits(theta)
        z = np.clip(raw, -2.9, 2.9)
        numer = remaining * np.exp(z)
        denom = self.total(numer)
        loss = self.w @ (np.log(denom) - self.total(targets*z)) + .5*penalty*(theta @ theta)
        delta = (numer/denom[self.owner] - targets)*self.w[self.owner]*(np.abs(raw) < 2.9)
        by_hand = np.add.reduceat(self.f*delta[:,None], self.starts, axis=0)
        gradient = self.g.T @ by_hand
        return loss, gradient.ravel() + penalty*theta

    def draw_stage(self, rng):
        # Uniform random prefix of the observed copies. The remaining copies in
        # hand give a soft target for the next draw without replacement.
        removed = np.zeros_like(self.hand)
        for i,j in zip(self.starts,self.ends):
            ids = np.repeat(np.arange(i,j), self.hand[i:j])
            picked = rng.permutation(ids)[:rng.integers(len(ids))]
            np.add.at(removed, picked, 1)
        rest = self.hand - removed
        return self.pool-removed, rest/self.total(rest)[self.owner]

    def evaluate(self, weights):
        rate = np.exp(np.clip(self.logits(weights), -2.9, 2.9))
        total = self.total(rate*self.pool)
        picked = np.repeat(rate, self.hand)
        starts = np.cumsum(self.sizes)-self.sizes
        # Choose physical copies of each printed card, then sum over every
        # ordering of these copies by exact subset dynamic programming.
        logp = self.total(logchoose(self.pool, self.hand))
        for k in np.unique(self.sizes):
            indices = np.flatnonzero(self.sizes == k)
            for ix in np.array_split(indices, 1+len(indices)//256):
                chosen = picked[starts[ix,None]+np.arange(k)]
                logp[ix] += np.log(unordered(total[ix], chosen))
        return dict(mean=float(logp.mean()), balanced=float(np.average(logp, weights=self.w)),
                    formats={f:float(logp[self.fmt==f].mean()) for f in FORMATS})


def logchoose(n, k):
    return gammaln(n+1)-gammaln(k+1)-gammaln(n-k+1)


@lru_cache(None)
def levels(k):
    masks = np.arange(1 << k)
    bits = 1 << np.arange(k)
    included = (masks[:,None] & bits) != 0
    result = []
    for size in range(1,k+1):
        group = masks[included.sum(1)==size]
        rows, cols = np.where(included[group])
        source = (group[rows] ^ bits[cols]).reshape(-1,size)
        result.append((group,source,cols.reshape(-1,size)))
    return included.astype(float), result


def unordered(total, chosen):
    inc, steps = levels(chosen.shape[1])
    denominator = total[:,None] - chosen @ inc.T
    dp = np.ones_like(denominator)
    for group,source,cards in steps:
        dp[:,group] = (dp[:,source]*chosen[:,cards]/denominator[:,source]).sum(2)
    return dp[:,-1]


def fit(root, output):
    validate_pools(root)
    train = Dataset(rows(root,'train',500000000))
    valid = Dataset(rows(root,'validation',510000000))
    zero = np.zeros(128)
    best = valid.evaluate(zero)
    print(json.dumps(dict(training=train.info, validation=valid.info, uniform=best)), flush=True)
    remaining, targets = train.draw_stage(np.random.default_rng(42))
    winner = None
    for penalty in (10., 1., .1):
        result = minimize(train.objective, zero, jac=True, method='L-BFGS-B',
                          args=(remaining, targets, penalty), options={'maxiter':300})
        if not result.success:
            raise RuntimeError(result.message)
        for scale in (.65, 1., 1.35):
            weights = scale*result.x
            score = valid.evaluate(weights)
            trial = dict(score=score, penalty=penalty, scale=scale)
            print(json.dumps(trial), flush=True)
            if score['balanced'] > best['balanced']:
                best = score
                winner = dict(schema='retention-v1', weights=weights.reshape(8,16).tolist(), **trial)
    if winner:
        output.write_text(json.dumps(winner, indent=2, allow_nan=False)+'\n')
    print(json.dumps(dict(selected=best, sha256=digest(output) if winner else None)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    fit(args.root, args.output)
