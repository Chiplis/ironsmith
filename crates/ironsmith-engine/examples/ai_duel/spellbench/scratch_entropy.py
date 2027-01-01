"""Fork PPO with a smaller exploration bonus, preserving optimizer state."""
import argparse,json
from pathlib import Path
from scratch import read,atomic
from scratch_continue import fork


def branch(parent,dest,n,coef):
    assert 0 <= coef <= 0.01
    fork(parent,dest,n,1.)
    ck=read(dest/'latest.pt')
    cfg=json.loads((dest/'config.json').read_text())
    for obj in (ck['state'],cfg):
        obj.update(entropy_coef=coef,entropy_since=n)
    atomic(dest/'config.json',cfg)
    atomic(dest/'latest.pt',ck)


if __name__=='__main__':
    p=argparse.ArgumentParser()
    for name in ('parent','dest'):
        p.add_argument(name,type=Path)
    p.add_argument('--n',type=int,required=True)
    p.add_argument('--coef',type=float,required=True)
    branch(**vars(p.parse_args()))
