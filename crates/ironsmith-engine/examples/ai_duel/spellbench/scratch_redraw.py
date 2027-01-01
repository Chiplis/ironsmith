"""Estimate opening value using self-play and independent London redraw samples."""
import argparse,os,json,torch
from pathlib import Path
import numpy as np
from torch import nn
from scratch import read,atomic,digest,actor
from scratch_london import openings,decks
from scratch_wide import Wide


def collect(root,dest):
    assert json.loads((root/'london-check.json').read_text())['verified']==512
    pool=decks(root/'wide400')
    vocab=read(root/'wide400/375000.pt')['state']['cards']
    rows=[]
    for index,name in enumerate(['context110','context125','joint150','anchor175','sharp200',
                                'league225','window250','control300','aux300','combat300','wide300','wide400']):
        for path in sorted((root/name).glob('batch-*.json')):
            for g in json.loads(path.read_text()):
                if g['error'] or g['winner'] is None:
                    continue
                depth=[e.get('mulligans',0) for e in g['events']]
                for s,d,hand in openings(pool,g['pair'],g['seed'],depth):
                    if d!=depth[s] or d>3 or g['roles'][s]!='live':
                        continue
                    assert d==g['metrics'][s].get('redraw',0)
                    rows.append([g['seed'],index,s,d,int(g['roles'][1-s]=='live'),
                                 int(g['winner']==s),*[vocab[k] for k in hand]])
        print(name,len(rows),flush=True)
    dest.mkdir(exist_ok=False)
    np.save(dest/'hands.npy',np.array(rows,dtype=np.int32))


if __name__=='__main__':
    import sys
    collect(*map(Path,sys.argv[1:]))
