"""Reduce sampling noise in a frozen combat policy, keeping greedy choices."""
import argparse,json
from pathlib import Path
import torch
from scratch import read, atomic
from scratch_continue import fork


def branch(parent,dest,n):
    ck=read(parent/f'{n}.pt')
    assert ck['state']['joint_lr']==ck['optimizer']['param_groups'][-1]['lr']==0
    assert 'fixed_since' in ck['state'] and 'combat_scale' not in ck['state']
    weights=ck['model']['effect.weight']
    assert torch.isfinite(weights).all()
    sharpened=weights*4
    assert torch.equal(weights,sharpened/4)
    fork(parent,dest,n,1.)
    ck['model']['effect.weight']=sharpened
    ck['state'].update(combat_scale=4.,scaled_since=n)
    cfg=json.loads((dest/'config.json').read_text())
    cfg.update(combat_scale=4.,scaled_since=n)
    atomic(dest/'config.json',cfg)
    atomic(dest/'latest.pt',ck)


if __name__=='__main__':
    p=argparse.ArgumentParser()
    for k in ['parent','dest']:
        p.add_argument(k,type=Path)
    p.add_argument('--n',type=int,required=True)
    branch(**vars(p.parse_args()))
