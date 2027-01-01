"""Training-only supervision from subsequent self-play decisions and terminal life."""
import argparse,json
from pathlib import Path
import numpy as np
import torch
from torch import nn
from torch.nn import functional as F
from scratch import read,atomic,digest
from scratch_window import Window
from scratch_exchange import schedule
from scratch_continue import fork


class Auxiliary(Window):
    def __init__(self,width):
        super().__init__(width)
        self.future=nn.Sequential(nn.Linear(64,96),nn.SiLU(),nn.Linear(96,266))


def turn(row):
    return round(float(row[1][0,1])*40)


def state_target(row):
    ids,x=row[:2]
    field=(ids[:,0]==2)&(x[:,35]>0)
    result=[x[0,2],x[0,12],x[0,3],x[0,13]]
    for col in (26,27):
        mask=field&(x[:,col]>0)
        result.extend([mask.sum()/6,x[mask,42].sum()])
    return result


def labels(games,samples):
    # Private labels live only here in the optimizer process. No label is
    # appended to an observation, passed to forward, or serialized to policy.
    result={}
    for game in games:
        if game['error']:
            continue
        final,life=game['end']
        future=[[],[]]
        for s,k,record in reversed(samples[game['seed']]):
            if record is None:
                continue
            row=record[0]
            now=turn(row)
            horizon=now+2
            target=np.zeros(266,dtype=np.float32)
            mask=np.zeros(11,dtype=np.float32)
            # Nearest recorded own decision at least two turns ahead.
            nxt=next((r for r in reversed(future[s]) if turn(r)>=horizon),None)
            if nxt is not None:
                target[:8]=state_target(nxt)
                mask[:8]=1
            elif final<=horizon:
                target[:2]=life[s]/20,life[1-s]/20
                mask[:2]=1
            target[8:10]=float(final<=horizon and life[s]<=0),float(final<=horizon and life[1-s]<=0)
            mask[8:10]=1
            # Only learner-vs-learner has a subsequent opposing hand record.
            if future[1-s] and game['roles']==['live','live']:
                other=future[1-s][-1]
                ids=other[0]
                hand=ids[ids[:,0]==1,1]
                if len(hand) and turn(other)<=horizon:
                    target[10:]=np.bincount(hand,minlength=256)/len(hand)
                    mask[10]=1
            result[id(row)]=(target,mask)
            future[s].append(row)
    return result


def auxiliary_loss(pred,items,device):
    targets,valid=zip(*items)
    t=torch.as_tensor(np.stack(targets),device=device)
    m=torch.as_tensor(np.stack(valid),device=device)
    def avg(x,w):
        return (x*w).sum()/w.sum().clamp(min=1)
    board=avg((pred[:,:8]-t[:,:8]).square(),m[:,:8])
    lethal=avg(F.binary_cross_entropy_with_logits(pred[:,8:10],t[:,8:10],reduction='none'),m[:,8:10])
    hand=avg(-(pred[:,10:].log_softmax(1)*t[:,10:]).sum(1),m[:,10])
    return 0.1*board+0.03*lethal+0.01*hand


def forward_loss(net,inputs,rows,targets,device):
    activations=[]
    def save(module,args,out):
        activations.append(out[:,0])
    handle=net.norm.register_forward_hook(save)
    try:
        logits,value=net(*inputs)
    finally:
        handle.remove()
    assert len(activations)==1
    extra=auxiliary_loss(net.future(activations[0]),[targets[id(r)] for r in rows],device)
    return logits,value,extra


def branch(parent,dest,n):
    torch.manual_seed(81941)
    ck=read(parent/f'{n}.pt')
    model=Auxiliary(ck['state']['joint_width'])
    diff=model.load_state_dict(ck['model'],strict=False)
    assert not diff.unexpected_keys and all(k.startswith('future.') for k in diff.missing_keys)
    groups=ck['optimizer']['param_groups']
    params=list(model.parameters())
    start=len(params)-len(list(model.future.parameters()))
    assert sum((g['params'] for g in groups),[])==list(range(start))
    rate=0.0007
    groups.append(dict(groups[0],lr=rate,params=list(range(start,len(params)))))
    ck['model']=model.state_dict()
    ck['state'].update(aux_since=n,aux_lr=rate)
    fork(parent,dest,n,1.)
    atomic(dest/'assigned-roles.json',schedule(parent,n,50000))
    cfg=json.loads((dest/'config.json').read_text())
    cfg.update(arm='aux',arm_start=n,seed_aux=81941,horizon=2,
               aux_coefficients=[0.1,0.03,0.01],schedule_hash=digest(dest/'assigned-roles.json'),
               optimizer_rates=[g['lr'] for g in groups])
    atomic(dest/'config.json',cfg)
    atomic(dest/'latest.pt',ck)


if __name__=='__main__':
    p=argparse.ArgumentParser()
    for name in ('parent','dest'):
        p.add_argument(name,type=Path)
    p.add_argument('--n',type=int,default=250000)
    branch(**vars(p.parse_args()))
