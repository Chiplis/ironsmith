"""Learn whether a visible runner-up action is better from paired terminal outcomes."""
import gzip,json,os,sys
from pathlib import Path
import torch
from torch import nn
import numpy as np
from scratch import read,atomic,digest,actor,encode,pack
from scratch_pairs import fingerprint
from scratch_distill import design
from scratch_context import public_features
from scratch_window import windows
from scratch_wide import Wide

KINDS=['contested','block','target','cast']

def inputs(net,ids,x,y,v):
    act=ids[:,:,0]==6
    name=ids[:,:,1]
    rows=torch.arange(len(ids))
    a=y.argmax(1)
    mask=(name==name[rows,a,None])&(x[:,:,4]>0)&(x[rows,a,4,None]>0)
    mask[rows,a]=True
    b=y.masked_fill(mask,-1e9).argmax(1)
    valid=(act&~mask).any(1)
    contested=((ids[:,:,0]==2)&(x[:,:,27]>0)&(x[:,:,35]>0)&(x[:,:,34]==0)).any(1)
    flags=torch.stack([contested&(act&(x[:,:,15]>0)).any(1),
                       (act&(x[:,:,17]>0)).any(1),
                       (~act|(x[:,:,7:10].sum(2)>0)).all(1),
                       (x[rows,a,4]+x[rows,b,4]>0)&~(act&(x[:,:,3]>0)).any(1)],1)
    valid=valid&flags.any(1)
    kind=flags.long().argmax(1)
    src,_,ctx,menu=public_features(ids,x)
    gap=(y[rows,a]-y[rows,b]).clamp(0,12)
    def option(j):
        return torch.cat([menu[rows,j],net.ident(src[rows,j]),net.ident(name[rows,j])],1)
    fa,fb=option(a),option(b)
    extra=design(ids,x)[0]*(kind<2)[:,None]
    data=torch.cat([flags.float(),gap[:,None],v[:,None],ctx,windows(ids,x),fa,fb,fa-fb,extra],1)
    return data,a,b,kind,valid


class Vote(nn.Module):
    def __init__(self,width):
        super().__init__()
        self.register_buffer('center',torch.zeros(width))
        self.register_buffer('scale',torch.ones(width))
        self.models=nn.ModuleList(nn.Sequential(nn.Linear(width,48),nn.SiLU(),nn.Dropout(.30),nn.Linear(48,4)) for _ in range(5))
        self.register_buffer('threshold',torch.full((4,),.60))

    def forward(self,f,k):
        z=((f-self.center)/self.scale).clamp(-4,4)
        return torch.stack([m(z).gather(1,k[:,None]).flatten() for m in self.models])


class Preference(Wide):
    def __init__(self,width,n):
        super().__init__(width)
        self.vote=Vote(n)

    def forward(self,ids,x,phase):
        y,v=super().forward(ids,x,phase)
        f,a,b,k,valid=inputs(self,ids,x,y,v)
        p=self.vote(f,k).sigmoid().mean(0)
        if hasattr(self,'eligible'):
            valid=valid&torch.tensor(self.eligible,dtype=torch.bool)
        ix=torch.where(valid&(p>self.vote.threshold[k]))[0]
        if hasattr(self,'changed'):self.changed=ix.tolist()
        y[ix,b[ix]]=y[ix,a[ix]]+1
        return y,v


@torch.no_grad()
def dataset(folder,net,cards,rounds):
    pieces=[]
    stats=dict(baseline=0,branches=0,errors=0,seconds=0)
    for i in range(rounds):
        with gzip.open(folder/f'{i:04}.json.gz') as f:part=json.load(f)
        for k in stats:stats[k]+=part['stats'][k]
        assert all(g['roles']==['live','live'] for g in part['games'])
        for j in range(0,len(part['records']),64):
            records=part['records'][j:j+64]
            rows=[encode(r['obs'],r['hist'],cards) for r in records]
            assert all(fingerprint(row)==r['hash'] for row,r in zip(rows,records))
            ids,x,phase=pack(rows,'cpu')
            y,v=net(ids,x,phase)
            f,a,b,k,valid=inputs(net,ids,x,y,v)
            for l,(row,r) in enumerate(zip(rows,records)):
                assert valid[l] and KINDS[int(k[l])]==r['kind'],(r['kind'],k[l],valid[l])
                assert a[l]==row[3]+r['original'] and b[l]==row[3]+r['alternate']
            label=torch.tensor([(r['outcomes'][1]-r['outcomes'][0])/2 for r in records])
            pieces.append((f,k,label,torch.full_like(k,i%5)))
    print(stats,flush=True)
    return [torch.cat(t) for t in zip(*pieces)],stats


def counts(p,y,mask):
    use=p&mask
    return [int(use.sum()),int((y[use]>0).sum()),int((y[use]<0).sum())]


def train(source,folder,dest,rounds):
    torch.set_num_threads(1)
    torch.manual_seed(82527)
    path=source/'375000.pt'
    cfg=json.loads((folder/'config.json').read_text())
    assert cfg['parent']==digest(path) and cfg['casts']=='all'
    ck=read(path)
    net=actor(path)
    (X,k,y,fold),stats=dataset(folder,net,ck['state']['cards'],rounds)
    train=fold>=2
    valid=fold==1
    test=fold==0
    model=Vote(X.shape[1])
    model.center.copy_(X[train].mean(0))
    model.scale.copy_(X[train].std(0).clamp(min=.12))
    opt=torch.optim.AdamW(model.parameters(),lr=.002,weight_decay=.1)
    tr=torch.where(train&(y!=0))[0]
    va=valid&(y!=0)
    loss=nn.BCEWithLogitsLoss()
    best=float('inf')
    for epoch in range(28):
        model.train()
        for ids in tr[torch.randperm(len(tr))].split(96):
            pred=model(X[ids],k[ids])
            target=(y[ids]>0).float().expand_as(pred)
            l=loss(pred,target)
            opt.zero_grad()
            l.backward()
            opt.step()
        model.eval()
        with torch.no_grad():
            value=float(loss(model(X[va],k[va]).mean(0),(y[va]>0).float()))
            if value<best:
                best=value
                selected=epoch+1
                weights={n:w.clone() for n,w in model.state_dict().items()}
    model.load_state_dict(weights)
    with torch.no_grad():
        pred=model(X,k).sigmoid().mean(0)
        report={}
        for i,name in enumerate(KINDS):
            # Enable a category only when a majority of changed decisive validation
            # outcomes favor the alternate. Do not gate on the test split.
            group=k==i
            use=pred>model.threshold[i]
            n,pos,neg=counts(use,y,valid&group)
            if pos<=neg or pos+neg<8:model.threshold[i]=1.
            report[name]=dict(validation=[n,pos,neg],threshold=float(model.threshold[i]),
                               test=counts(pred>model.threshold[i],y,test&group),
                               all_test=counts(group,y,test))
    stats.update(width=X.shape[1],train=len(tr),validation=int(va.sum()),epoch=selected,
                 logloss=best,report=report,parent=cfg['parent'])
    print(stats,flush=True)
    result=Preference(ck['state']['joint_width'],X.shape[1])
    diff=result.load_state_dict(ck['model'],strict=False)
    assert not diff.unexpected_keys and all(n.startswith('vote.') for n in diff.missing_keys)
    result.vote.load_state_dict(model.state_dict())
    ck['preference']=stats
    ck['model']=result.state_dict()
    ck.pop('optimizer')
    dest.mkdir(exist_ok=False)
    for name in ['actor','pool.json','pilot.json','0.pt','validation.jsonl.gz','375000.pt']:
        os.link(source/name,dest/name)
    atomic(dest/'config.json',stats)
    atomic(dest/'effect.pt',ck)
    os.link(dest/'effect.pt',dest/'latest.pt')
    actor(dest/'effect.pt')


if __name__=='__main__':train(*map(Path,sys.argv[1:4]),int(sys.argv[4]))
