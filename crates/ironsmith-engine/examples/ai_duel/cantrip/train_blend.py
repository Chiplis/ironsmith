"""Cross-fit a game-dependent blend of board, race and card evaluators."""
import argparse
import json
from pathlib import Path

import numpy as np
from scipy import sparse
from scipy.special import expit, logit
import torch

from train_card_value import (BASE, Data, build, digest, games, metrics, optimize, parameters,
                              projection, validate_pools, vocabulary)
from train_guide_value import read


def contexts(x):
    # Keep continuous gates so that crossing a threshold cannot flip a move.
    life = np.minimum(x[:, 0], x[:, 34])
    force = x[:, 14] + x[:, 48]
    lands = np.minimum(x[:, 8], x[:, 42])
    return np.column_stack([np.ones(len(x)), np.clip(1-x[:, 110]*2, 0, 1),
                            np.clip(x[:, 110]-.5, 0, 1), np.minimum(force, 1),
                            np.clip(1-life*2, 0, 1), np.clip(1-lands*2, 0, 1),
                            np.minimum((x[:, 5]+x[:, 39])*.5, 1)])


def design(x, scores):
    z = logit(np.clip(scores, .001, .999))
    return (contexts(x)[:, :, None] * z[:, None, :]).reshape(len(x), -1)


def rotation(g, start, n):
    r = (g['seed'] - start) // n
    if r not in (0, 1):
        raise ValueError('unexpected rotation')
    return r


def predictions(root, heads):
    original = json.loads(BASE.read_bytes())
    texts = json.loads((root/'train.json').read_bytes())['cards']
    table = json.loads((root/'cardvalue.json').read_bytes())
    names = sorted(table[1].keys() | original[1].keys())
    prior = parameters(original, names)
    transform = projection(names, texts, vocabulary(texts), .65)
    # The second rotation has new pairings and new shuffles of the same decks.
    # Every training score must come from a model fitted on the other rotation.
    records = list(games(root, 'train', 460000000))
    n = len(json.loads((root/'train.json').read_bytes())['decks']) // 2 * 4
    parts = [[(f,g) for f,g in records if rotation(g, 460000000, n) == r] for r in (0,1)]
    fits = [optimize(build(rows, names, original), transform, prior, 25., 0.) for rows in parts]
    def features(records, models):
        obs = [s['x'] for _,g in records for s in g['samples']]
        x = torch.tensor(obs, dtype=torch.float32)
        with torch.no_grad():
            pos = torch.stack([h(x).sigmoid() for h in heads[:4]]).mean(0).numpy()
            race = torch.stack([h(x).sigmoid() for h in heads[4:]]).mean(0).numpy()
        data = build(records, names, original)
        if len(models) == 1:
            cards = expit(data.x @ models[0])
        else:
            first = sum(len(g['samples']) for _,g in parts[0])
            cards = expit(np.r_[data.x[:first] @ models[1], data.x[first:] @ models[0]])
        scores = np.column_stack([pos, race, cards])
        data.x = sparse.csr_matrix(design(x.numpy(), scores))
        return data, scores
    train, _ = features(parts[0]+parts[1], fits)
    valid, scores = features(list(games(root, 'validation', 470000000)), [parameters(table, names)])
    return train, valid, scores


def fit(root, output):
    validate_pools(root)
    torch.set_num_threads(1)
    torch.manual_seed(42)
    heads, _ = read(root/'deep.bin')
    train, valid, scores = predictions(root, heads)
    base = np.zeros(train.x.shape[1])
    base[:3] = [.65*.65, .35*.65, .35]
    z = logit(np.clip(scores @ base[:3], 1e-6, 1-1e-6))
    ref = Data(z[:,None], valid.y, valid.w, valid.pairs, valid.info)
    before = metrics(ref, np.ones(1))
    best = None
    result = dict(train=train.info, validation=valid.info, before=before, trials=[])
    for count in (3, len(base)):
        t = sparse.eye(len(base), count, format='csr')
        for penalty in (2., 10., 50., 250.):
            for contrast in (0., .25, 1.):
                coef = optimize(train, t, base, penalty, contrast)
                score = metrics(valid, coef)
                trial = dict(count=count, penalty=penalty, contrast=contrast, **score)
                result['trials'].append(trial)
                if score['loss'] < before['loss'] and score['matched_loss'] < (best or before)['matched_loss']:
                    best, fitted = trial, coef
    if best:
        model = dict(schema='search-blend-v1', weights=fitted.reshape(-1,3).tolist())
        output.write_text(json.dumps(model, indent=2, allow_nan=False)+'\n')
        result.update(sha256=digest(output), guide=digest(root/'deep.bin'),
                      cards=digest(root/'cardvalue.json'))
    print(json.dumps(dict(result, selected=best), indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    fit(args.root, args.output)
