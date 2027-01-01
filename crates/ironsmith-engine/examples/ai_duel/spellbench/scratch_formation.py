"""Conditional comparison of coordinated attacks with the existing combat model."""
import argparse, gzip, json, os
from pathlib import Path
import numpy as np
import torch
from scratch import atomic, digest, encode, pack, read, actor
from scratch_london import London
from scratch_pairs import fingerprint
from scratch_effect import oriented, fit


def race(ids,x):
    creatures = (ids[:,:,0]==2) & (x[:,:,35]>0)
    own = creatures & (x[:,:,26]>0)
    foe = creatures & (x[:,:,27]>0)
    ready = (x[:,:,34]==0)
    available = own & ready & (x[:,:,47]==0)
    blockers = foe & ready
    power = (10*x[:,:,42]).clamp(min=0)
    tough = 10*(x[:,:,43]-x[:,:,46])
    life = x[:,0,2]*20
    opp = x[:,0,12]*20

    def n(mask):
        return mask.float().sum(1)

    def strength(mask):
        return (power*mask).sum(1)

    def high(mask):
        return (power*mask).amax(1)

    def floor_damage(attack,defense):
        # Lower bound under a simplified one-blocker-per-attacker model.
        ordered = (power*attack).sort(dim=1,descending=True).values
        rank = torch.arange(x.size(1),device=x.device)[None,:]
        return (ordered*(rank>=n(defense)[:,None])).sum(1)

    direct = floor_damage(available,blockers)
    counter = floor_damage(foe,own & ~available)
    held = floor_damage(foe,own)
    f = [life/20,opp/20,x[:,0,3],x[:,0,13]]
    for mask in (available,blockers,foe):
        f.extend([n(mask)/3,strength(mask)/6,high(mask)/4,
                  (tough*mask).amax(1)/4,
                  strength(mask & (x[:,:,48]>0))/4,
                  strength(mask & (x[:,:,53]>0))/4,
                  n(mask & (x[:,:,50]>0)),n(mask & (x[:,:,52]>0))])
    for damage,hp in ((direct,opp),(counter,life),(held,life),
                      (strength(available),opp),(strength(foe),life)):
        f.extend([damage/8, (damage+1e-4>=hp).float(),
                  ((damage-hp)/5).clamp(-1,1)])
    f.extend([(n(available)>n(blockers)).float(),(n(blockers)==0).float(),
              (high(available)>=high(blockers)).float()])
    return torch.stack(f,1), n(available)>=2


class Formation(London):
    def __init__(self,width):
        super().__init__(width)
        self.register_buffer('race_coef',torch.zeros(2,47))

    def forward(self,ids,x,phase):
        y,val=super().forward(ids,x,phase)
        yes=(ids[:,:,0]==6) & (x[:,:,15]>0)
        if not yes.any():
            return y,val
        X,multi=race(ids,x)
        score=X@self.race_coef[:,1:].T+self.race_coef[:,0]
        margin,move=score.max(1)
        choose=multi & (margin>0.25) & yes.any(1)
        forced=(yes==(move[:,None]==1)).float()
        return torch.where(choose[:,None] & (ids[:,:,0]==6),forced,y),val


def train(source,folder,dest,rounds):
    cfg=json.loads((folder/'config.json').read_text())
    path=source/'effect.pt'
    assert cfg['parent']==digest(path)
    ck=read(path)
    cards=ck['state']['cards']
    records=[]
    errors=0
    for i in range(rounds):
        with gzip.open(folder/f'{i:04}.json.gz') as f:
            part=json.load(f)
        errors+=len(part['errors'])
        records.extend(part['records'])
    xs=[]
    multi=[]
    for i in range(0,len(records),128):
        chunk=records[i:i+128]
        rows=[encode(r['obs'],r['hist'],cards) for r in chunk]
        for r,row in zip(chunk,rows):
            assert fingerprint(row)==r['hash']
            assert len(r['old'])>=2 and any(k!=r['move'] for k in r['old'])
        ids,x,_=pack(rows,'cpu')
        f,m=race(ids,x)
        xs.append(f.numpy())
        multi.extend(m.tolist())
    X=np.vstack(xs)
    y=np.array([oriented(r) for r in records])
    held=np.array([((r['seed']-cfg['base'])//128)%5==0 for r in records])
    move=np.array([r['move'] for r in records])
    weights=torch.zeros(2,X.shape[1]+1)
    stats={}
    for j in (0,1):
        use=(move==j)&np.array(multi)
        tr=use&~held&(y!=0)
        if tr.sum()>=20:
            weights[j]=torch.tensor(fit(X[tr],y[tr],5.))
    scores=X@weights[:,1:].numpy().T+weights[:,0].numpy()
    for j in (0,1):
        use=(move==j)&np.array(multi)
        test=use&held
        flip=test&(scores.argmax(1)==j)&(scores[:,j]>0.25)
        stats[str(j)]=[int(z.sum()) for z in (use&~held&(y!=0),test&(y!=0),flip&(y>0),flip&(y<0),flip)]
    summary=dict(config=cfg,rounds=rounds,errors=errors,alternatives=len(records),
                 heldout="round mod 5 equals zero",
                 fields=["train_changed","test_changed","gained","lost","switched"],
                 by_move=stats)
    print(json.dumps(summary))
    ck['model']['race_coef']=weights
    ck['formation_fit']=summary
    dest.mkdir(exist_ok=False)
    for name in ('actor','pool.json','pilot.json','0.pt','validation.jsonl.gz'):
        os.link(source/name,dest/name)
    (dest/'matched').mkdir()
    os.link(path,dest/'matched/effect.pt')
    atomic(dest/'config.json',summary)
    atomic(dest/'effect.pt',ck)
    os.link(dest/'effect.pt',dest/'latest.pt')
    actor(dest/'effect.pt')


if __name__=='__main__':
    torch.set_num_threads(1)
    p=argparse.ArgumentParser()
    for name in ('source','folder','dest'):
        p.add_argument(name,type=Path)
    p.add_argument('--rounds',type=int,required=True)
    train(**vars(p.parse_args()))
