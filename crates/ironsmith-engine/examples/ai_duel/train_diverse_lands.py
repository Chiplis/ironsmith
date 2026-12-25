"""Distill early land sequencing from sampled draws with native pip matching."""
from collections import Counter
import json
from pathlib import Path
import random
import subprocess
import sys
import tempfile

import numpy as np
from train_lands import learn

sys.path.insert(0, str(Path(__file__).parent / 'spellbench'))
from diverse import validate_pools


def collect(root, split, deals):
    pool = json.loads((root/f'{split}.json').read_bytes())
    cards = list(pool['cards'].items())
    index = {name: i for i, (name, _) in enumerate(cards)}
    lands = {i for i, (_, text) in enumerate(cards)
             if any(line.startswith('Type:') and 'Land' in line.split('—')[0].split()
                    for line in text.splitlines())}
    decks = [[index[k] for k, n in deck['main'].items() for _ in range(n)]
             for deck in pool['decks']]
    rng = random.Random(560000000 if split == 'train' else 560100000)
    rows, roots = [], []

    def branch(hand, board, draws):
        opts = sorted(lands.intersection(hand))
        if not opts:
            return None
        idx = len(rows)
        rows.append([d, hand, board, opts])
        children = []
        if draws:
            for land in opts:
                rest = hand.copy()
                rest.remove(land)
                children.append(branch(rest + draws[:1], board+[land], draws[1:]))
        return idx, children

    for d, deck in enumerate(decks):
        for _ in range(deals):
            deal = rng.sample(deck, 10)
            hand = deal[:7]
            if not 2 <= sum(c in lands for c in hand) <= 5:
                continue
            board = []
            if rng.random() < .5:
                first = rng.choice([c for c in hand if c in lands])
                board.append(first)
                hand.remove(first)
                hand.append(deal[7])
            if len(lands.intersection(hand)) >= 2:
                roots.append(branch(hand, board, deal[7+len(board):9+len(board)]))

    with tempfile.TemporaryDirectory(dir=root) as folder:
        path = Path(folder)/'deals.json'
        path.write_text(json.dumps(dict(cards=cards, decks=decks, rows=rows)))
        result = subprocess.run([root/'joint-arena', 'land-rows', path], check=True,
                                stdout=subprocess.PIPE)
    encoded = {idx: scores for idx, scores, _ in map(json.loads, result.stdout.splitlines())}

    def evaluate(node):
        if node is None or node[0] not in encoded:
            return None
        idx, children = node
        # Reward access to a spell on curve and breadth of castable options.
        # Spells remain in hand. This estimates availability, not resolved effects.
        value = np.array([x[16] + .25*x[12] + .2*x[14] for x, _ in encoded[idx]])
        for i, child in enumerate(children):
            if child is not None:
                nxt = evaluate(child)
                if nxt is None:
                    return None
                value[i] += .8*nxt.max()
        return value

    examples = []
    for node in roots:
        scores = evaluate(node)
        if scores is None or np.ptp(scores) < 1e-5:
            continue
        idx = node[0]
        x, prior = zip(*encoded[idx])
        examples.append((x, prior, int(scores.argmax()), rows[idx][0], scores))
    print(split, len(examples), Counter(pool['decks'][e[3]]['format'] for e in examples))
    return examples


def train(root, out):
    validate_pools(root)
    training = collect(root, 'train', 60)
    weights = learn(training)
    valid = collect(root, 'validation', 300)
    gaps = []
    for x, prior, _, _, values in valid:
        pick = max(range(len(x)), key=lambda i: (np.dot(x[i], weights), prior[i], i))
        old = max(range(len(x)), key=lambda i: (prior[i], i))
        gaps.append([max(values)-values[i] for i in (old, pick)])
    print('validation mean opportunity loss, prior and learned', np.mean(gaps, axis=0))
    model = json.loads((root/'ui115.json').read_bytes())
    model['land_choice'] = dict(schema='ironsmith-land-choice-v1', search=False,
        weights=weights.tolist(), checks=[[x[0], float(np.dot(weights, x[0]))]
                                          for x, *_ in training[:5]])
    out.write_text(json.dumps(model, separators=(',', ':'), allow_nan=False))


if __name__ == '__main__':
    train(*map(Path, sys.argv[1:]))
