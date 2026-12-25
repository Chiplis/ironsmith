"""Compare one legal intervention per continuation using the native strategy runner."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import random
import subprocess
import threading

from duels import digest, panel_schedule


def probes(menus, seed):
    # Choose before looking at the result. Stratify by land, other
    # priority and attacks so long games do not crowd out early decisions.
    groups = {}
    for i, m in enumerate(menus, 1):
        kind = m['kind']
        if kind == 'priority' and m['rows'][0][9] > 0:
            kind = 'land'
        groups.setdefault(kind, []).append(i)
    rng = random.Random(seed)
    chosen = []
    for group in groups.values():
        chosen.append(group[0])
        if len(group) > 1:
            chosen.append(rng.choice(group[1:]))
    return sorted(chosen)


def collect(root, split, seed, rounds, workers, timeout, prompts=False):
    pool = root / f'{split}.json'
    model = root / 'ui115.json'
    binary = root / 'frozen'
    decks = json.loads(pool.read_text())['decks']
    schedule = [[s + i % 2, pair] for i, (s, pair) in
                enumerate(panel_schedule(decks, seed, rounds))]
    out = root / f'trials-{split}-{seed}'
    out.mkdir(exist_ok=True)
    manifest = dict(schedule=schedule, timeout=timeout,
                    hashes={p.name: digest(p) for p in [pool, model, binary]})
    if prompts:
        manifest['mode'] = 'catalog'
    meta = out / 'manifest.json'
    if meta.exists() and json.loads(meta.read_text()) != manifest:
        raise ValueError('trial inputs changed')
    meta.write_text(json.dumps(manifest))

    def play(entry):
        s, pair = entry
        path = out / f'{s}.jsonl'
        if path.exists():
            return
        command = [binary, 'catalog' if prompts else 'strategy', pool, *map(str, pair), model, model]
        games = []
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              text=True) as proc:
            timer = threading.Timer(timeout, proc.kill)
            timer.start()
            try:
                todo = [0]
                for probe in todo:
                    proc.stdin.write(json.dumps([s, 2, probe]) + '\n')
                    proc.stdin.flush()
                    line = proc.stdout.readline()
                    if not line:
                        break
                    g = json.loads(line)
                    if (g['pair'], g['seed'], g['probe'], g['seat']) != (pair, s, probe, 2):
                        raise ValueError('mismatched replay')
                    games.append(g)
                    if not probe and not g['error']:
                        todo.extend(probes(g['menus'], s))
            finally:
                proc.stdin.close()
                proc.wait()
                timer.cancel()
        if proc.returncode and proc.returncode != -9:
            raise RuntimeError(f'runner failed for {s} with {proc.returncode}')
        tmp = path.with_suffix('.tmp')
        tmp.write_text(''.join(json.dumps(g)+'\n' for g in games))
        tmp.replace(path)
        print(s, decks[pair[0]]['format'], len(games), len(todo),
              sum(1 for g in games if g['error']), flush=True)

    with ThreadPoolExecutor(workers) as executor:
        list(executor.map(play, schedule))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('--split', choices=['train', 'validation'], required=True)
    parser.add_argument('--seed', type=int, required=True)
    parser.add_argument('--rounds', type=int, default=1)
    parser.add_argument('--workers', type=int, default=1)
    parser.add_argument('--timeout', type=int, default=60)
    parser.add_argument('--prompts', action='store_true', help='intervene on routine choices')
    args = parser.parse_args()
    collect(**vars(args))
