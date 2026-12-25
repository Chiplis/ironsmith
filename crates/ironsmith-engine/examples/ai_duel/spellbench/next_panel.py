"""Sample unseen single-face catalog lists by format before evaluation."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from catalog_decks import FORMATS, source, supported
from diverse import modal_lands, pool_payload


def prepare(root, name, pathways=False):
    manifest = Path(__file__).with_name('diverse-lists.jsonl')
    previous = [json.loads(row)['split'] for row in manifest.read_text().splitlines()]
    if name in previous:
        raise ValueError('panel already pinned')
    ids, boards, required = set(), set(), set()
    for split in previous:
        for d in json.loads((root/f'{split}.json').read_bytes())['decks']:
            ids.add(d['id'])
            boards.add(tuple(sorted(d['main'].items())))
    groups = {}
    for fmt in FORMATS:
        groups[fmt] = []
        def order(file):
            return hashlib.sha256(f'{name}/{file.stem}'.encode()).digest()
        for file in sorted((Path('catalog')/fmt/'details').glob('*.json'), key=order):
            d = json.loads(file.read_bytes())
            if d['id'] in ids or d.get('commanders'):
                continue
            main = Counter()
            for row in d['mainboard']:
                main[row['name']] += row['count']
            key = tuple(sorted(main.items()))
            if key in boards or sum(main.values()) != 60 or min(main.values()) < 1:
                continue
            boards.add(key)
            ids.add(d['id'])
            required.update(main)
            groups[fmt].append(dict(id=d['id'], name=d['name'], format=fmt, main=main, split=name))
    cards, backs = {}, {}
    with open('cards.json') as stream:
        for line in stream:
            if line.lstrip().startswith('{'):
                card = json.loads(line.strip().rstrip(','))
                if card['name'] in required and card.get('layout') in (
                        'normal', 'saga', 'class', 'leveler', 'prototype', 'case'):
                    cards[card['name']] = source(card)
                faces = modal_lands(card) if pathways else None
                if faces and faces[0]['name'] in required:
                    backs[faces[0]['name']] = faces[1]['name']
                    cards.update({face['name']: source(face) for face in faces})
    checked, failed = set(), set()
    chosen = []
    for fmt, group in groups.items():
        unique, extra = {}, []
        for deck in group:
            keys = deck['main'].keys()
            keys = keys | {backs[k] for k in keys if k in backs}
            if keys - cards.keys() or keys & failed:
                continue
            pending = keys - checked
            if pending:
                failed.update(supported(root/('hand-arena' if pathways else 'arena'), {k: cards[k] for k in pending}))
                checked.update(pending)
            if keys & failed:
                continue
            kind = deck['name'].casefold()
            if kind in unique:
                extra.append(deck)
            else:
                unique[kind] = deck
                if len(unique) == 8:
                    break
        sample = (list(unique.values()) + extra)[:8]
        print(fmt, [d['name'] for d in sample], flush=True)
        if len(sample) < 8:
            raise ValueError('insufficient distinct lists')
        chosen.extend(sample)
    payload = pool_payload(chosen, cards, backs)
    spec = dict(split=name, sha256=hashlib.sha256(payload.encode()).hexdigest(),
                ids=[d['format']+'/'+d['id'] for d in chosen])
    (root/f'{name}.json').write_text(payload)
    (root/f'{name}.jsonl').write_text(json.dumps(spec)+'\n')


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('root', type=Path)
    p.add_argument('name')
    p.add_argument('--pathways', action='store_true')
    args = p.parse_args()
    prepare(args.root, args.name, args.pathways)
