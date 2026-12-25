"""Collect equal-visit counterfactual spell menus for the joint planner."""
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess
import sys

from diverse import validate_pools
from duels import digest, panel_schedule


def schedule(decks):
    counts = Counter()
    for seed, pair in panel_schedule(decks, 540000000, 1):
        fmt = decks[pair[0]]['format']
        valid = counts[fmt] % 5 == 0
        counts[fmt] += 1
        yield seed, pair, fmt, valid


def extract(game, seed, pair):
    if (game['seed'], game['pair'], game['seat'], game['probe']) != (seed, pair, 2, 0):
        raise ValueError('unmatched game')
    if game['error']:
        return None
    menus = []
    for c in game['choices']:
        if 'rows' not in c:
            continue
        if c['visits'] != [3] * len(c['rows']) or len(c['values']) != len(c['rows']):
            raise ValueError('incomplete comparison')
        menus.append(c)
    return dict(seed=seed, winner=game['winner'], menus=menus)


def collect(root):
    validate_pools(root)
    out = root/'joint-trials'
    out.mkdir(exist_ok=True)
    binary, pool, pilot = [root/p for p in ('joint-arena', 'train.json', 'ui115.json')]
    model = json.loads(pilot.read_bytes())
    model['planner'].pop('direct')
    model['planner']['simulations'] = 8
    teacher = out/'teacher.json'
    teacher.write_text(json.dumps(model, separators=(',', ':')))
    tasks = list(schedule(json.loads(pool.read_bytes())['decks']))
    manifest = out/'manifest.json'
    params = json.dumps([tasks, {p.name: digest(p) for p in (binary, pool, pilot, teacher)}])
    if manifest.exists() and manifest.read_text() != params:
        raise ValueError('inputs changed')
    manifest.write_text(params)

    def play(task):
        seed, pair, fmt, valid = task
        path = out/f'{seed}.json'
        if path.exists():
            return json.loads(path.read_bytes())
        cmd = [binary, 'positions', pool, *map(str, pair), teacher, teacher]
        stdin = ''.join(json.dumps([s, 2, 0])+'\n' for s in (seed, seed+1))
        env = {k: v for k, v in os.environ.items() if not k.startswith('PLANNER_')}
        try:
            result = subprocess.run(cmd, input=stdin, env=dict(env, PLANNER_MATCHED='3'),
                                    text=True, capture_output=True, timeout=120, check=True)
        except subprocess.TimeoutExpired:
            print('timeout', seed, flush=True)
            return []
        games = [extract(json.loads(line), s, pair) for s, line in
                 zip((seed, seed+1), result.stdout.splitlines(), strict=True)]
        if None in games:
            print('engine error', seed, flush=True)
            return []
        tmp = path.with_suffix('.tmp')
        tmp.write_text(json.dumps(games, separators=(',', ':')))
        tmp.replace(path)
        return games

    counts = Counter()
    with ThreadPoolExecutor(3) as pool_workers:
        for i, games in enumerate(pool_workers.map(play, tasks), 1):
            counts['games'] += len(games)
            counts['menus'] += sum(len(g['menus']) for g in games)
            if i == 1 or i % 10 == 0 or i == len(tasks):
                print(i, counts, flush=True)


if __name__ == '__main__':
    collect(Path(sys.argv[1]))
