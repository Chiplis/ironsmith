"""Count outright wins over every scheduled game, including interrupted pairs."""
from collections import Counter
import csv
import json
from pathlib import Path
import sys

from duels import panel_schedule


def results(decks, rows, seed, rounds):
    counts = Counter()
    formats = {}
    schedule = panel_schedule(decks, seed, rounds)
    for (expected, pair), row in zip(schedule, rows, strict=True):
        s, a, b, outcomes = row
        if (int(s), [int(a), int(b)]) != (expected, pair) or len(outcomes) != 2:
            raise ValueError('wrong deal')
        fmt = decks[pair[0]]['format']
        for seat, winner in enumerate(outcomes):
            if winner not in '01DET-':
                raise ValueError('wrong outcome')
            key = {'D': 'draw', 'E': 'error', 'T': 'timeout', '-': 'pending'}.get(
                winner, 'win' if str(seat) == winner else 'loss')
            counts[key] += 1
            formats.setdefault(fmt, Counter())[key] += 1
    return counts, formats


if __name__ == '__main__':
    pool, path, seed, rounds = sys.argv[1:]
    decks = json.loads(Path(pool).read_bytes())['decks']
    with Path(path).open() as src:
        reader = csv.reader(src, delimiter='\t')
        if next(reader) != ['seed', 'deck0', 'deck1', 'ironsmith']:
            raise ValueError('wrong opponent')
        counts, formats = results(decks, reader, int(seed), int(rounds))
    print(counts, 'scheduled win rate', counts['win']/counts.total())
    for name, result in sorted(formats.items()):
        print(name, result)
