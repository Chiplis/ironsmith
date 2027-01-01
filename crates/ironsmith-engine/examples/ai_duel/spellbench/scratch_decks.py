"""Route policy residuals using only cards visible to the acting player."""
import argparse,json
from pathlib import Path
import torch
from torch import nn
from scratch import read,atomic
from scratch_window import Window,windows
from scratch_affinity import target_terms
from scratch_continue import fork


def evidence(ids,x,lookup):
    zone,name,_,_=ids.unbind(-1)
    own=(zone==1)|(((zone==2)|(zone==3)|(zone==5))&(x[:,:,26]>0))
    votes=(lookup[name]*own[:,:,None]).sum(1)
    best=votes.amax(1,keepdim=True)
    hit=((votes==best)&(best>0)).float()
    return hit/hit.sum(1,keepdim=True).clamp(min=1)


class DeckWindow(Window):
    def __init__(self,width):
        super().__init__(width)
        self.register_buffer('membership',torch.zeros(256,8))
        self.special=nn.Sequential(nn.Linear(19+4+32+18+4,64),nn.SiLU(),
                                   nn.Linear(64,32),nn.SiLU(),nn.Linear(32,8,bias=False))
        nn.init.zeros_(self.special[-1].weight)

    def forward(self,ids,x,phase):
        y,v=super().forward(ids,x,phase)
        mix=evidence(ids,x,self.membership)
        source,terms,mask=target_terms(ids,x)
        name=ids[:,:,1]
        src=torch.where(mask,source,name)
        shared=torch.cat([windows(ids,x),x[:,0,2:4],x[:,0,12:14]],1)
        design=torch.cat([x[:,:,:19],terms,self.ident(src).detach(),self.ident(name).detach(),
                          shared[:,None,:].expand(-1,x.shape[1],-1)],2)
        delta=(self.special(design)*mix[:,None,:]).sum(2)
        return y+delta*(ids[:,:,0]==6),v


def branch(parent,dest,n):
    torch.manual_seed(43125)
    ck=read(parent/f'{n}.pt')
    assert 'window_since' in ck['state'] and 'deck_since' not in ck['state']
    model=DeckWindow(ck['state']['joint_width'])
    diff=model.load_state_dict(ck['model'],strict=False)
    assert not diff.unexpected_keys and all(k=='membership' or k.startswith('special.') for k in diff.missing_keys)
    pool=json.loads((parent/'pool.json').read_text())['decks']
    assert len(pool)==8
    for j,deck in enumerate(pool):
        for name in deck['main']:
            k=ck['state']['cards'][name]
            assert k>1
            model.membership[k,j]=1
    groups=ck['optimizer']['param_groups']
    params=list(model.parameters())
    start=len(params)-len(list(model.special.parameters()))
    assert sum((g['params'] for g in groups),[])==list(range(start))
    rate=0.001
    groups.append(dict(groups[0],lr=rate,params=list(range(start,len(params)))))
    ck['model']=model.state_dict()
    ck['state'].update(deck_since=n,deck_lr=rate)
    fork(parent,dest,n,1.)
    cfg=json.loads((dest/'config.json').read_text())
    cfg.update(deck_since=n,deck_lr=rate,optimizer_rates=[g['lr'] for g in groups],seed_deck=43125)
    atomic(dest/'config.json',cfg)
    atomic(dest/'latest.pt',ck)


if __name__=='__main__':
    p=argparse.ArgumentParser()
    for name in ('parent','dest'):
        p.add_argument(name,type=Path)
    p.add_argument('--n',type=int,required=True)
    branch(**vars(p.parse_args()))
