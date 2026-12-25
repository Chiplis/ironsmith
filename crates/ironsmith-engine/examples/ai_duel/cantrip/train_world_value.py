"""Model sampled search leaves using both seats' observations of one position."""
import argparse
import json
from pathlib import Path

import torch
from torch.nn import functional as F

from train_diverse import digest, probabilities, samples, train, validate_pools
from train_guide_value import read, write


def joint(x):
    """Replace 34 redundant board differences with the other seat's 34 hand features."""
    if len(x) % 2 or x.shape[1] != 224:
        raise ValueError('expected pairs of 224-wide observations')
    result = x.clone()
    hand = torch.cat([x[:, 102:110], x[:, 197:202], x[:, 203:224]], dim=1)
    result[:, 68:102] = hand.view(-1, 2, 34).flip(1).reshape(-1, 34)
    return result


@torch.no_grad()
def transfer(head):
    # Move each own-minus-opponent coefficient to its two source columns.
    # Equivalent at initialization for positions without clipped differences.
    w = head.a.weight
    w[:, :34] += w[:, 68:102]
    w[:, 34:68] -= w[:, 68:102]
    w[:, 68:102].zero_()


@torch.no_grad()
def report(heads, data):
    x, y, w = data
    pred = probabilities(heads, x)
    a, b = pred[0::2], pred[1::2]
    p = (a + 1 - b) / 2
    return dict(states=len(p), disagreement=float((a+b-1).abs().mean()),
                accuracy=float(((p > .5) == y[::2].bool()).float().mean()),
                loss=float(F.binary_cross_entropy(p.clamp(1e-6, 1-1e-6), y[::2], weight=w[::2])))


def fit(root, base, output):
    torch.set_num_threads(1)
    torch.manual_seed(42)
    validate_pools(root)
    heads, roles = read(base)
    data, training = samples(root, 'train', [240000000, 320000000, 330000000, 350000000],
                             paired_views=True)
    valid, validation = samples(root, 'validation', [250000000, 310000000], paired_views=True)
    result = dict(training=training, validation=validation, base=digest(base),
                  before=report(heads, valid))
    data = joint(data[0]), *data[1:]
    valid = joint(valid[0]), *valid[1:]
    for h in heads:
        transfer(h)
    result['epochs'] = [train(h, data, valid, .0002, 25) for h in heads]
    write(output, heads, roles)
    result['after'] = report(read(output)[0], valid)
    # A per-seat guide must never load these weights using the old layout.
    output.write_bytes(b'ISWORLD1' + output.read_bytes()[8:])
    print(json.dumps(dict(result, output=digest(output)), indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('root', 'base', 'output'):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    fit(args.root, args.base, args.output)
