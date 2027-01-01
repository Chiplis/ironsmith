"""Bounded combat residual and regularized tree targets for the wide transformer."""
import torch
from torch import nn
from scratch_wide import Wide

class Guided(Wide):
    def __init__(self,width):
        super().__init__(width)
        self.search_policy=nn.Linear(256,1,bias=False)
        nn.init.zeros_(self.search_policy.weight)
        self.labels={}

    def forward(self,ids,x,phase):
        features=[]
        hook=self.norm.register_forward_hook(lambda m,inp,out:features.append(out))
        try:
            y,v=super().forward(ids,x,phase)
        finally:
            hook.remove()
        assert len(features)==1
        act=ids[:,:,0]==6
        combat=act&((x[:,:,15]+x[:,:,17])>0)
        residual=2.5*torch.tanh(self.search_policy(features[0]).squeeze(-1))
        return y+combat.float()*residual,v

    def guidance_loss(self,rows,logits,pred,terminal):
        selected=[(i,self.labels[id(row)]) for i,row in enumerate(rows) if id(row) in self.labels]
        if not selected:return logits.new_zeros(())
        indices=[]; slots=[]; targets=[]; weight=[]; value=[]; before=[]
        for i,label in selected:
            opts,pi,certainty,q,prior=label
            indices.append(i)
            slots.append([int(a)+rows[i][3] for a in opts])
            targets.append(pi)
            before.append(prior)
            weight.append(certainty)
            value.append(.65*q+.35*terminal[i])
        def tensor(a):return logits.new_tensor(a)
        ix=torch.tensor(indices,device=logits.device)
        choices=torch.tensor(slots,device=logits.device)
        logp=logits[ix].gather(1,choices).log_softmax(1)
        ce=-(logp*tensor(targets)).sum(1)
        stay=-(logp*tensor(before)).sum(1)
        error=(pred[ix]-tensor(value)).square()
        return (tensor(weight)*(ce+.4*error)+.30*stay).sum()*2./len(rows)
