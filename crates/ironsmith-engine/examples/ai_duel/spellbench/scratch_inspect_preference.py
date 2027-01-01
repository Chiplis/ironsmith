import torch
import scratch as s
from collections import Counter
from scratch_preference import inputs
net=s.actor(s.ROOT/'prefer375'/'effect.pt')
parent=s.actor(s.ROOT/'wide400'/'375000.pt')
cards=s.read(s.ROOT/'wide400'/'375000.pt')['state']['cards']
names={i:n for n,i in cards.items()}
torch.set_num_threads(1)
counts=Counter()
by_game=Counter()
class Audit(s.Arena):
    @torch.inference_mode()
    def predict(self,req):
        ids,x,ph=s.pack([a[-1][1] for a in req],'cpu')
        y,v=parent(ids,x,ph)
        f,a,b,k,valid=inputs(net,ids,x,y,v)
        p=net.vote(f,k).sigmoid().mean(0)
        ix=torch.where(valid&(p>net.vote.threshold[k]))[0]
        for j in ix.tolist():
            key=req[j][2]
            def choice(i):
                return names.get(int(ids[j,i,1]),'pass') if not x[j,i,0] else 'pass'
            counts[choice(a[j]),choice(b[j])]+=1
            by_game[key]+=1
        super().predict(req)
jobs=[[1440000000+2*i,p] for i,(_,p) in enumerate(s.schedule(8,1440000000,1))]
s.play(s.ROOT/'prefer375',net,cards,jobs,{i:['live','live'] for i,p in jobs},{},7,False,Audit)
print(sum(counts.values()),counts.most_common(15),by_game.most_common(6))
