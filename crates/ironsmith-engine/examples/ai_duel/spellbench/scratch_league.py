"""Replace the sampled historical half with a fixed greedy self-play rival."""
import argparse,json,os
from pathlib import Path
from scratch import read,atomic,actor,digest
from scratch_continue import fork


def branch(parent,dest,rival,n):
    ck=read(parent/f'{n}.pt')
    aux=read(rival)
    assert aux['state']['cards']==ck['state']['cards']
    assert 'london' in aux and aux['state']['done']<=n
    assert digest(parent/'effect.pt')==ck['state']['challenger']
    actor(rival)
    fork(parent,dest,n,1.)
    os.link(rival,dest/'rival.pt')
    os.replace(dest/'rival.pt',dest/'effect.pt')
    ck['state'].update(league=True,league_since=n,challenger=digest(rival))
    cfg=json.loads((dest/'config.json').read_text())
    cfg.update(league=True,league_since=n,challenger=dict(source=str(rival),digest=digest(rival),mode='greedy',games='batch // 2'))
    atomic(dest/'config.json',cfg)
    atomic(dest/'latest.pt',ck)


if __name__=='__main__':
    p=argparse.ArgumentParser()
    for name in ('parent','dest','rival'):
        p.add_argument(name,type=Path)
    p.add_argument('--n',type=int,required=True)
    branch(**vars(p.parse_args()))
