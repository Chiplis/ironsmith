"""Fit the card-specific search evaluator to diverse terminal outcomes."""
import argparse
from collections import Counter, defaultdict
from dataclasses import dataclass
import json
from pathlib import Path
import sys

import numpy as np
from scipy import sparse
from scipy.optimize import minimize
from scipy.special import expit
from sklearn.feature_extraction.text import TfidfVectorizer

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from catalog_decks import source
from spellbench.diverse import FORMATS, validate_pools
from spellbench.duels import digest

BASE = Path(__file__).with_name('ace-value.json')


@dataclass
class Data:
    x: sparse.csr_matrix
    y: np.ndarray
    w: np.ndarray
    pairs: np.ndarray
    info: dict


def games(root, split, seed, limit=None):
    pool = root / f'{split}.json'
    decks = json.loads(pool.read_bytes())['decks']
    dest = root / f'{split}-{seed}'
    meta = json.loads((dest/'manifest.json').read_bytes())
    expected = {p.name: digest(p) for p in (pool, root/'ui115.json', root/'card-arena')}
    if (not meta['card_samples'] or meta['seed'] != seed or meta['hashes'] != expected
            or meta['policy'] != 'v115-ui' or any(d['split'] != split for d in decks)):
        raise ValueError('wrong runner, split or policy')
    seen = set()
    for i, pair in enumerate(meta['tasks'][:limit]):
        start = seed + i * meta['games']
        for g in map(json.loads, (dest/f'games-{i:04}.jsonl').read_text().splitlines()):
            s = g['seed']
            if (g['pair'] != pair or g['bots'] != [meta['policy']]*2 or g['error']
                    or g['winner'] not in (0, 1) or s in seen or not start <= s < start+meta['games']
                    or not g['samples'] or decks[pair[0]]['format'] != decks[pair[1]]['format']):
                raise ValueError('invalid game')
            seen.add(s)
            yield decks[pair[0]]['format'], g


def card_counts(row):
    field, enemy = row['field']
    bag = Counter((name, 0) for name in field)
    bag.subtract((name, 0) for name in enemy)
    bag.update((name, 1) for name in row['hand'])
    return bag


def parameters(model, names):
    board, table = model
    return np.r_[board, np.asarray([table.get(k, [0., 0.]) for k in names]).ravel()]


def build(records, names, baseline):
    idx = {name: i for i, name in enumerate(names)}
    terms, target, prior, sizes, formats = [], [], [], [], []
    offsets, indices, counts = [0], [], []
    groups, decks, used = defaultdict(lambda: [[], []]), set(), set()
    for fmt, g in records:
        decks.update(g['pair'])
        sizes.append(len(g['samples']))
        formats.append(fmt)
        for sample, row in zip(g['samples'], g['cards'], strict=True):
            seat = sample['seat']
            y = int(g['winner'] == seat)
            if seat not in (0, 1) or y != sample['y'] or len(row['terms']) != 29:
                raise ValueError('invalid seat, target or board')
            key = (*g['pair'], g['seed'] % 2, sample['turn'], seat)
            groups[key][y].append(len(terms))
            terms.append(row['terms'])
            target.append(y)
            prior.append(row['prior'])
            for (name, zone), count in card_counts(row).items():
                used.add(name)
                if name in idx and count:
                    indices.append(2*idx[name]+zone)
                    counts.append(count)
            offsets.append(len(counts))
    n = Counter(formats)
    if set(n) != set(FORMATS):
        raise ValueError('missing format')
    cards = sparse.csr_matrix((counts, indices, offsets), shape=(len(terms), 2*len(names)))
    x = sparse.hstack([sparse.csr_matrix(terms), cards], format='csr')
    if not np.allclose(expit(x @ parameters(baseline, names)), prior, atol=1e-5, rtol=0):
        raise ValueError('score differs from native player')
    w = np.repeat([len(sizes)/(len(n)*n[f]*k) for f,k in zip(formats, sizes)], sizes)
    pairs = np.asarray([(i,j) for losses,wins in groups.values() for i in wins for j in losses],
                       dtype=int).reshape(-1, 2)
    info = dict(games=len(sizes), positions=len(terms), formats=n, decks=len(decks),
                observed_cards=len(used), scored_before=len(used & baseline[1].keys()),
                matched=len(pairs))
    return Data(x, np.array(target), w, pairs, info)


def doc(k, text):
    return text.replace(k, ' selfcard ').lower()


def vocabulary(texts):
    v = TfidfVectorizer(ngram_range=(1, 2), token_pattern=r'\{[^}]+\}|\w+', min_df=3,
                        max_features=4096, sublinear_tf=True)
    return v.fit(doc(k, text) for k, text in texts.items())


def projection(names, texts, v, id_scale):
    rows = v.transform(doc(k, texts.get(k, '')) for k in names)
    shared = sparse.kron(rows, sparse.eye(2), format='csr')
    private = sparse.eye(2*len(names))*id_scale
    # Train two text predictors, one for permanents and one for cards in hand.
    return sparse.block_diag([sparse.eye(29), sparse.hstack([private, shared])], format='csr')


def optimize(data, transform, base, penalty, contrast):
    x, y, w = data.x, data.y, data.w
    # Omit inactive optimizer dimensions. Apply the text fit to the full
    # dictionary only once after solving on the training vocabulary.
    active = np.unique(x.indices)
    columns = np.unique(transform[active].indices)
    small = transform[active][:, columns]
    x = x[:, active]
    win, lose = data.pairs.T
    if contrast and not len(win):
        raise ValueError('no matched pairs')
    def objective(theta):
        z = x @ (base[active] + small @ theta)
        loss = (w * (np.logaddexp(0, z) - y*z)).sum() + .5 * penalty * (theta**2).sum()
        delta = w * (expit(z) - y)
        if contrast:
            margin = z[lose] - z[win]
            scale = contrast * w.sum() / len(win)
            loss += scale * np.logaddexp(0, margin).sum()
            correction = scale * expit(margin)
            np.add.at(delta, win, -correction)
            np.add.at(delta, lose, correction)
        grad = small.T @ (x.T @ delta)
        return loss, grad + penalty * theta
    result = minimize(objective, np.zeros(len(columns)), jac=True, method='L-BFGS-B',
                      options={'maxiter': 200, 'ftol': 1e-8})
    if not result.success:
        raise RuntimeError(result.message)
    return base + transform[:, columns] @ result.x


def metrics(data, coef):
    z = data.x @ coef
    win, lose = data.pairs.T
    return dict(loss=float(np.average(np.logaddexp(0,z)-data.y*z, weights=data.w)),
                accuracy=float(np.average((z>0)==data.y, weights=data.w)),
                matched_loss=float(np.logaddexp(0,z[lose]-z[win]).mean()),
                matched_accuracy=float((z[win]>z[lose]).mean()))


def bulk(path):
    with path.open() as src:
        for line in src:
            if line.lstrip().startswith('{'):
                c = json.loads(line.strip().rstrip(','))
                if c.get('layout') in ('normal','saga','class','leveler','case','prototype'):
                    yield c['name'], source(c)


def fit(root, output, bulk_path, limit=None):
    validate_pools(root)
    base = json.loads(BASE.read_bytes())
    train_texts = json.loads((root/'train.json').read_bytes())['cards']
    v = vocabulary(train_texts)
    texts = dict(bulk(bulk_path))
    texts.update(train_texts)
    names = sorted(texts.keys() | base[1].keys())
    original = parameters(base, names)
    train = build(games(root, 'train', 460000000, limit), names, base)
    valid = build(games(root, 'validation', 470000000, limit), names, base)
    before = metrics(valid, original)
    print(json.dumps(dict(training=train.info, validation=valid.info, before=before)), flush=True)
    best, fitted = None, original
    for scale in (0., .65):
        t = projection(names, texts, v, scale)
        for penalty in (5., 25., 125.):
            for contrast in (0., 1.):
                coef = optimize(train, t, original, penalty, contrast)
                score = metrics(valid, coef)
                trial = dict(scale=scale, penalty=penalty, contrast=contrast, **score)
                print(json.dumps(trial), flush=True)
                if score['loss'] < before['loss'] and score['matched_loss'] < (
                        best or before)['matched_loss']:
                    best, fitted = trial, coef
    if best:
        table = {k: row.round(7).tolist() for k,row in zip(names, fitted[29:].reshape(-1,2))
                 if np.max(np.abs(row)) > 1e-6}
        model = [fitted[:29].round(7).tolist(), table]
        if not np.allclose(parameters(model, names), fitted, atol=1.1e-6):
            raise ValueError('serialization mismatch')
        output.write_text(json.dumps(model, allow_nan=False, separators=(',', ':')))
    print(json.dumps(dict(selected=best, sha256=digest(output) if best else None)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--bulk', type=Path, default=Path('cards.json'))
    parser.add_argument('--limit', type=int)
    args = parser.parse_args()
    fit(args.root, args.output, args.bulk, args.limit)
