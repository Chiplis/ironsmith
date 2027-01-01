"""Learn a per-spell score from public casting windows and battlefield features."""
from pathlib import Path
import argparse,json
import torch
from torch import nn
from scratch import read,atomic
from scratch_continue import fork
from scratch_effect import ContextTactical


def windows(ids,x):
    z=ids[:,:,0]
    stack=z==3
    units=(z==2)&(x[:,:,35]>0)
    f=[x[:,0,0], (~stack.any(1)).float()]
    for col in (26,27):
        side=x[:,:,col]>0
        group=units&side
        f.extend([
            (side&stack).any(1).float(),
            group.any(1).float(),
            (~group.any(1)).float(),
            (group&(x[:,:,34]==0)).any(1).float(),
            (group&(x[:,:,60]>0)).any(1).float(),
            (group&(ids[:,:,3]!=0)).any(1).float(),
            (group*x[:,:,42]).amax(1)*2.,
            (group*x[:,:,43]).amax(1)*2.,
        ])
    return torch.stack(f,1)


class Window(ContextTactical):
    def __init__(self,width):
        super().__init__(width)
        self.window=nn.Embedding(256,18,padding_idx=0)
        nn.init.zeros_(self.window.weight)

    def forward(self,ids,x,phase):
        y,v=super().forward(ids,x,phase)
        options=(ids[:,:,0]==6)&((x[:,:,4]+x[:,:,5])>0)
        score=(self.window(ids[:,:,1])*windows(ids,x)[:,None,:]).sum(2)
        return y+options.float()*score,v


def branch(parent,dest,n):
    ck=read(parent/f'{n}.pt')
    assert 'joint_since' in ck['state'] and 'window_since' not in ck['state']
    model=Window(ck['state']['joint_width'])
    diff=model.load_state_dict(ck['model'],strict=False)
    assert not diff.unexpected_keys and diff.missing_keys==['window.weight']
    params=list(model.parameters())
    assert params[-1] is model.window.weight and params[-2] is model.effect.weight
    groups=ck['optimizer']['param_groups']
    assert sum((g['params'] for g in groups),[])==list(range(len(params)-1))
    rate=0.0125
    groups.append(dict(groups[0],lr=rate,params=[len(params)-1]))
    ck['model']=model.state_dict()
    ck['state'].update(window_since=n,window_lr=rate)
    fork(parent,dest,n,1.)
    cfg=json.loads((dest/'config.json').read_text())
    cfg.update(window_since=n,window_lr=rate,optimizer_rates=[g['lr'] for g in groups])
    atomic(dest/'config.json',cfg)
    atomic(dest/'latest.pt',ck)


if __name__=='__main__':
    p=argparse.ArgumentParser()
    for name in ('parent','dest'):
        p.add_argument(name,type=Path)
    p.add_argument('--n',type=int,required=True)
    branch(**vars(p.parse_args()))
