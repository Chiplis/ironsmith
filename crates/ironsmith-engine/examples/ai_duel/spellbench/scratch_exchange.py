"""A bounded learned adjustment to the frozen combat specialist."""
import json, argparse, torch
from pathlib import Path
from torch import nn
import numpy as np
from scratch import read,atomic,jobs_for,digest
from scratch_continue import fork
from scratch_window import Window


class Exchange(nn.Module):
    def __init__(self):
        super().__init__()
        self.identity=nn.Embedding(256,8,padding_idx=0)
        self.unit=nn.Sequential(nn.Linear(36+8+4+8,32),nn.SiLU())
        self.joint=nn.Sequential(nn.Linear(32*4+22+7,64),nn.SiLU(),nn.Linear(64,2))
        nn.init.zeros_(self.joint[-1].weight)
        nn.init.zeros_(self.joint[-1].bias)

    def forward(self,ids,x):
        zone,name,obj,other=ids.unbind(-1)
        block=(zone==6)&(x[:,:,17]>0)
        yes=block|((zone==6)&(x[:,:,15]>0))
        field=(zone==2)&(x[:,:,35]>0)
        mine=field&(x[:,:,26]>0)
        foe=field&~mine
        i=(obj*yes.long()).sum(1,keepdim=True)
        j=(other*yes.long()).sum(1,keepdim=True)
        index=torch.arange(x.shape[1],device=x.device)[None,:]
        p=x[:,:,42]
        t=x[:,:,43]-x[:,:,46]
        a=p.gather(1,i)
        b=t.gather(1,i)
        linked=x.gather(1,other[:,:,None].expand(-1,-1,64))
        links=linked[:,:,[42,43,48,52]]*(other!=0)[:,:,None]
        hit=(a>0)&((a+1e-5>=t)|(x[:,:,52].gather(1,i)>0))
        take=(p>0)&((p+1e-5>=b)|(x[:,:,52]>0))
        early=(x[:,:,50]+x[:,:,51])>0
        first=early.gather(1,i)
        dies=take&~(first&~early&hit)
        kills=hit&~(early&~first&take)
        rel=torch.stack([(index==i).float(),(index==j).float(),
                         ((other==j)&(other>0)).float(),a-t,p-b,
                         kills.float(),dies.float(),(dies&kills).float()],2)
        u=self.unit(torch.cat([x[:,:,26:62],self.identity(name),links,rel],2))
        def total(mask):
            return (u*mask[:,:,None]).sum(1)/3
        prior=mine&(x[:,:,59]>0)
        attack=foe&(x[:,:,60]>0)
        available=mine&(x[:,:,34]==0)&~prior&(index!=i)
        def power(mask):
            return (p*mask).sum(1)
        situation=torch.stack([power(prior),power(attack),power(available),
            power(foe)-x[:,0,2]*2,power(prior)+a[:,0]-x[:,0,12]*2,
            power(foe&(x[:,:,34]==0)),block.any(1).float()],1)
        focus=u.gather(1,i[:,:,None].expand(-1,1,32))[:,0]
        peak=(u*field[:,:,None]).amax(1)
        score=self.joint(torch.cat([focus,total(mine),total(foe),peak,x[:,0,:22],situation],1))
        delta=score.gather(1,block.any(1,keepdim=True).long())
        return yes.float()*(3*torch.tanh(delta/3))


class CombatWindow(Window):
    def __init__(self,width):
        super().__init__(width)
        self.exchange=Exchange()

    def forward(self,ids,x,phase):
        logits,v=super().forward(ids,x,phase)
        return logits+self.exchange(ids,x),v


def schedule(parent,n,count):
    ck=read(parent/f'{n}.pt')
    assert ck['state']['league']
    cursor=ck['state']['cursor']
    rng=np.random.default_rng(714903)
    schedule={}
    for offset in range(0,count+1024,128):
        jobs,roles=jobs_for(cursor+offset,128,rng,n)
        for key,pair in jobs:
            schedule[str(key)]=dict(pair=pair,roles=['live' if v=='live' else 'effect' for v in roles[key]])
    return schedule


def branch(parent,dest,n,mode):
    torch.manual_seed(221734)
    ck=read(parent/f'{n}.pt')
    assert ck['state']['joint_lr']==0 and 'window_since' in ck['state']
    if mode=='combat':
        net=CombatWindow(ck['state']['joint_width'])
        diff=net.load_state_dict(ck['model'],strict=False)
        assert not diff.unexpected_keys and all(k.startswith('exchange.') for k in diff.missing_keys)
        params=list(net.parameters())
        groups=ck['optimizer']['param_groups']
        start=len(params)-len(list(net.exchange.parameters()))
        assert sum((g['params'] for g in groups),[])==list(range(start))
        rate=0.00045
        groups.append(dict(groups[0],lr=rate,params=list(range(start,len(params)))))
        ck['model']=net.state_dict()
        ck['state'].update(exchange_since=n,exchange_lr=rate)
    else:
        assert mode=='control'
    fork(parent,dest,n,1.)
    atomic(dest/'assigned-roles.json',schedule(parent,n,50000))
    cfg=json.loads((dest/'config.json').read_text())
    cfg.update(arm=mode,arm_start=n,schedule_hash=digest(dest/'assigned-roles.json'),
               optimizer_rates=[g['lr'] for g in ck['optimizer']['param_groups']],
               seed_exchange=221734,role_seed=714903)
    atomic(dest/'config.json',cfg)
    atomic(dest/'latest.pt',ck)


if __name__=='__main__':
    p=argparse.ArgumentParser()
    for name in ('parent','dest'):
        p.add_argument(name,type=Path)
    p.add_argument('--n',type=int,default=250000)
    p.add_argument('--mode',choices=['combat','control'],required=True)
    branch(**vars(p.parse_args()))
