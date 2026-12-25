"""Build disjoint six-format pools and collect labelled games from the native duel engine."""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import random
import subprocess

FORMATS = ('pauper', 'standard', 'pioneer', 'modern', 'legacy', 'vintage')


def split(pools, out):
    groups = {name: [] for name in FORMATS}
    cards, ids, boards = {}, set(), set()
    for path in pools:
        pool = json.loads(path.read_text())
        for name, text in pool['cards'].items():
            if cards.setdefault(name, text) != text:
                raise ValueError(f'inconsistent source for {name}')
        for deck in pool['decks']:
            board = tuple(sorted(deck['main'].items()))
            if deck['id'] in ids or board in boards:
                continue
            ids.add(deck['id'])
            boards.add(board)
            groups[deck['format']].append(deck)
    for group in groups.values():
        group.sort(key=lambda d: hashlib.sha256(('retrain1/' + d['id']).encode()).digest())
        if len(group) < 24:
            raise ValueError('insufficient distinct lists')
    out.mkdir(parents=True, exist_ok=True)
    for label, lo, hi in [('test', 0, 8), ('dev', 8, 14), ('validation', 14, 18), ('train', 18, None)]:
        decks = [dict(d, split=label) for group in groups.values() for d in group[lo:hi]]
        used = {k: cards[k] for d in decks for k in d['main']}
        file = out / (label + '.json')
        payload = json.dumps(dict(decks=decks, cards=used), sort_keys=True)
        if file.exists() and file.read_text() != payload:
            raise ValueError(f'{file} changed')
        file.write_text(payload)
        print(label, hashlib.sha256(payload.encode()).hexdigest(), Counter(d['format'] for d in decks))


def validate_pools(root):
    """Verify every available pinned pool, including new evaluation panels."""
    ids, boards = set(), set()
    manifest = Path(__file__).with_name('diverse-lists.jsonl')
    for spec in map(json.loads, manifest.read_text().splitlines()):
        name = spec['split']
        pool = root/f'{name}.json'
        if name not in ('train', 'validation', 'dev', 'test') and not pool.exists():
            continue
        payload = pool.read_bytes()
        if hashlib.sha256(payload).hexdigest() != spec['sha256']:
            raise ValueError(f'changed pool: {name}')
        for d in json.loads(payload)['decks']:
            board = tuple(sorted(d['main'].items()))
            if d['id'] in ids or board in boards:
                raise ValueError('deck leakage')
            ids.add(d['id'])
            boards.add(board)


def modal_lands(card):
    """Only land/land pairs use this runner's explicit back-face land action."""
    faces = card.get('card_faces', [])
    if (card.get('layout') == 'modal_dfc' and len(faces) == 2
            and all(f.get('type_line') == 'Land' for f in faces)):
        return faces
    return None


def pool_payload(decks, cards, backs):
    used = {k: cards[k] for d in decks for k in d['main']}
    links = {k: dict(back=backs[k], transform=False) for k in used if k in backs}
    for link in links.values():
        used[link['back']] = cards[link['back']]
    payload = dict(decks=decks, cards=used)
    if links:
        payload['links'] = links
    return json.dumps(payload, sort_keys=True)


def restore(out):
    """Recreate the exact versioned pools from the catalog and bulk card data."""
    import sys
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from catalog_decks import source

    path = Path(__file__).with_name('diverse-lists.jsonl')
    manifest = {r['split']: r for r in map(json.loads, path.read_text().splitlines())}
    out.mkdir(parents=True, exist_ok=True)
    pools = {}
    for label, spec in manifest.items():
        decks = []
        for key in spec['ids']:
            fmt, ident = key.split('/')
            d = json.loads((Path('catalog') / fmt / 'details' / (ident + '.json')).read_text())
            main = Counter()
            for row in d['mainboard']:
                main[row['name']] += row['count']
            decks.append(dict(format=fmt, id=ident, name=d['name'], main=main, split=label))
        pools[label] = decks
    needed = {n for decks in pools.values() for d in decks for n in d['main']}
    cards, backs = {}, {}
    with open('cards.json') as stream:
        for line in stream:
            if line.lstrip().startswith('{'):
                card = json.loads(line.strip().rstrip(','))
                if card['name'] in needed:
                    cards[card['name']] = source(card)
                faces = modal_lands(card)
                if faces and faces[0]['name'] in needed:
                    backs[faces[0]['name']] = faces[1]['name']
                    cards.update({face['name']: source(face) for face in faces})
    for label, decks in pools.items():
        payload = pool_payload(decks, cards, backs)
        if hashlib.sha256(payload.encode()).hexdigest() != manifest[label]['sha256']:
            raise ValueError(f'catalog or compiler inputs changed for {label}')
        (out / (label + '.json')).write_text(payload)


def collect(root, label, rounds, games, workers, seed, policy, timeout, mirrors=False, start=0, stop=None, cards=False, hands=False):
    pool = root / (label + '.json')
    decks = json.loads(pool.read_text())['decks']
    groups = [[i for i, d in enumerate(decks) if d['format'] == f] for f in FORMATS]
    rng = random.Random(seed)
    tasks = []
    for _ in range(rounds):
        for group in groups:
            rng.shuffle(group)
        for offset in range(0, max(map(len, groups)), 1 if mirrors else 2):
            for group in groups:
                if offset < len(group):
                    other = offset if mirrors else (offset + 1) % len(group)
                    tasks.append((group[offset], group[other]))
    dest = root / f'{label}-{seed}'
    dest.mkdir(exist_ok=True)
    if hands and cards:
        raise ValueError('choose one recording format')
    binary = root / ('hand-arena' if hands else 'card-arena' if cards else 'frozen')
    manifest = dict(seed=seed, games=games, policy=policy, tasks=tasks,
                    hashes={p.name: hashlib.sha256(p.read_bytes()).hexdigest()
                            for p in [pool, binary, root/'ui115.json']})
    if cards:
        manifest['card_samples'] = True
    if hands:
        manifest['hand_samples'] = True
    for option in policy.partition(':')[2].split(','):
        name, _, value = option.partition('=')
        if name in ('reader', 'value') and value != 'off':
            manifest['hashes'][name] = hashlib.sha256(Path(value).read_bytes()).hexdigest()
    meta = dest/'manifest.json'
    data = json.dumps(manifest, sort_keys=True)
    if meta.exists() and meta.read_text() != data:
        raise ValueError('collection inputs changed')
    if not meta.exists():
        meta.write_text(data)

    def play(entry):
        i, pair = entry
        path = dest / f'games-{i:04}.jsonl'
        if path.exists():
            return
        command = [binary, 'head-to-head', pool, *map(str, pair), root/'ui115.json']
        req = [[seed + i*games + j, [policy, policy]] for j in range(games)]
        env = dict(os.environ, IRONSMITH_RECORD='1', IRONSMITH_LONDON='1')
        env.pop('IRONSMITH_HAND_RECORD', None)
        if hands:
            env['IRONSMITH_HAND_RECORD'] = '1'
        env.pop('IRONSMITH_CARD_RECORD', None)
        if cards:
            env['IRONSMITH_CARD_RECORD'] = '1'
        if policy not in ('v115', 'v115-ui'):
            env['IRONSMITH_READER_RECORD'] = '1'
        try:
            proc = subprocess.run(command, env=env, input=''.join(json.dumps(x)+'\n' for x in req),
                                  capture_output=True, text=True, timeout=timeout)
            lines = proc.stdout.splitlines()
            if proc.returncode:
                print(i, proc.stderr[-300:], flush=True)
        except subprocess.TimeoutExpired as exc:
            lines = (exc.stdout or b'').decode().splitlines()
        rows = []
        for line, (s, bots) in zip(lines, req):
            row = json.loads(line)
            if (row['seed'], row['pair'], row['bots']) != (s, list(pair), bots):
                raise ValueError('record mismatch')
            if row['winner'] in (0, 1) and not row['error'] and row['samples']:
                if cards and (len(row['cards']) != len(row['samples']) or not all(row['cards'])):
                    raise ValueError('missing card records')
                if hands:
                    if not row['hands']:
                        raise ValueError('missing hand records')
                    del row['samples']
                    line = json.dumps(row, separators=(',', ':'))
                rows.append(line)
        print(i, decks[pair[0]]['format'], len(rows), len(lines), flush=True)
        tmp = path.with_suffix('.tmp')
        tmp.write_text(''.join(row+'\n' for row in rows))
        tmp.replace(path)

    with ThreadPoolExecutor(workers) as executor:
        list(executor.map(play, enumerate(tasks[start:stop], start)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('--hands', action='store_true', help='record public features and hand labels')
    parser.add_argument('--cards', action='store_true', help='include card identities in training data')
    parser.add_argument('--restore', action='store_true')
    parser.add_argument('--pools', nargs='+', type=Path)
    parser.add_argument('--split', choices=['train', 'validation'], default='train')
    parser.add_argument('--mirrors', action='store_true', help='pair each deck against itself')
    parser.add_argument('--rounds', type=int, default=1)
    parser.add_argument('--games', type=int, default=8)
    parser.add_argument('--workers', type=int, default=2)
    parser.add_argument('--seed', type=int, default=240000000)
    parser.add_argument('--start', type=int, default=0, help='first task index in this shard')
    parser.add_argument('--stop', type=int, help='exclusive last task index in this shard')
    parser.add_argument('--policy', default='v115')
    parser.add_argument('--timeout', type=int, default=60)
    a = parser.parse_args()
    if a.start < 0 or (a.stop is not None and a.stop <= a.start):
        parser.error('invalid task range')
    if a.restore:
        restore(a.root)
    elif a.pools:
        split(a.pools, a.root)
    else:
        collect(a.root, a.split, a.rounds, a.games, a.workers, a.seed, a.policy, a.timeout, a.mirrors,
                a.start, a.stop, a.cards, a.hands)
