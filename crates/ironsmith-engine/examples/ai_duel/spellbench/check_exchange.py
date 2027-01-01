"""Check identical inputs, logits and gradients before matched PPO arms."""
import gzip,json,torch,sys
from pathlib import Path
from scratch import pack,encode,actor,read,digest


def check(a,b):
    assert digest(a/'assigned-roles.json')==digest(b/'assigned-roles.json')
    cards=read(a/'latest.pt')['state']['cards']
    new,old=[actor(p/'latest.pt') for p in (a,b)]
    with gzip.open(a/'validation.jsonl.gz','rt') as f:
        data=list(map(json.loads,f))
    counts={}
    for start in range(0,len(data),64):
        group=data[start:start+64]
        rows=[encode(obs,hist,cards) for name,obs,hist,i in group]
        for (_,obs,hist,_),row in zip(group,rows):
            hidden=dict(obs,opponent_hand=['test'],future_draws=['test'])
            changed=encode(hidden,hist,cards)
            assert all((u==v).all() for u,v in zip(row[:2],changed[:2])) and row[2:]==changed[2:]
        tensors=pack(rows,'cpu')
        with torch.no_grad():
            y0,v0=old(*tensors)
        y,v=new(*tensors)
        assert torch.equal(y0,y) and torch.equal(v0,v)
        for j,(key,_,_,k) in enumerate(group):
            counts[key]=counts.get(key,0)+1
        y[torch.arange(len(rows)),[row[3]+g[3] for row,g in zip(rows,group)]].sum().backward()
    grad=new.exchange.joint[-1].weight.grad.norm(dim=1)
    assert (grad>0).all() and torch.isfinite(grad).all()
    opt=torch.optim.AdamW(new.exchange.parameters(),lr=0.00045)
    opt.step()
    with torch.no_grad():
        changed=0
        for start in range(0,len(data),64):
            group=data[start:start+64]
            rows=[encode(obs,hist,cards) for name,obs,hist,i in group]
            ids,x,phase=pack(rows,'cpu')
            delta=new.exchange(ids,x)
            allowed=(ids[:,:,0]==6)&((x[:,:,15]+x[:,:,17])>0)
            assert (delta[~allowed]==0).all()
            changed+=int((delta!=0).sum())
    assert changed>0
    print(dict(total=len(data),counts=counts,grad=grad.tolist(),updated=changed))


if __name__=='__main__':
    torch.set_num_threads(1)
    check(*map(Path,sys.argv[1:]))
