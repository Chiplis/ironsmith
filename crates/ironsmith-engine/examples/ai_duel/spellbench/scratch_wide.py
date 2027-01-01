"""Function-preserving expansion for a matched six-block PPO experiment."""
import argparse,json
from pathlib import Path
import torch
from torch import nn
from torch.nn import functional as F
from scratch import read,atomic,actor,digest
from scratch_window import Window
from scratch_continue import fork
from scratch_exchange import schedule


class WideBlock(nn.Module):
    def __init__(self):
        super().__init__()
        self.qkv=nn.Sequential(nn.LayerNorm(256),nn.Linear(256,768))
        self.proj=nn.Linear(256,256)
        self.ff=nn.Sequential(nn.LayerNorm(256),nn.Linear(256,1024),nn.GELU(),nn.Linear(1024,256))

    def forward(self,x,mask):
        b,n,d=x.shape
        q,k,v=self.qkv(x).reshape(b,n,3,8,32).permute(2,0,3,1,4)
        y=F.scaled_dot_product_attention(q,k,v,attn_mask=mask)
        x=x+self.proj(y.transpose(1,2).reshape(b,n,d))
        return x+self.ff(x)


class Wide(Window):
    def __init__(self,width):
        super().__init__(width)
        self.kind=nn.Embedding(9,256,padding_idx=0)
        self.name=nn.Embedding(256,256,padding_idx=0)
        self.phase=nn.Embedding(256,256)
        self.features=nn.Linear(64,256)
        self.links=nn.Linear(512,256,bias=False)
        self.blocks=nn.ModuleList(WideBlock() for _ in range(6))
        self.norm=nn.LayerNorm(256)
        self.policy=nn.Linear(256,1)
        self.value=nn.Linear(256,1)


@torch.no_grad()
def expand(old,net):
    # Four copies keep layer-normalization statistics unchanged. Each old
    # attention head becomes two copies with doubled head dimension.
    def norm(a,b):
        b.weight.copy_(a.weight.repeat(4))
        b.bias.copy_(a.bias.repeat(4))
    for attr in ('kind','name','phase'):
        getattr(net,attr).weight.copy_(getattr(old,attr).weight.repeat(1,4))
    net.features.weight.copy_(old.features.weight.repeat(4,1))
    net.features.bias.copy_(old.features.bias.repeat(4))
    net.links.weight.copy_(old.links.weight.reshape(64,2,64).repeat(4,1,4).reshape(256,512)/4)
    norm(old.norm,net.norm)
    for a,b in ((old.policy,net.policy),(old.value,net.value)):
        b.weight.copy_(a.weight.repeat(1,4)/4)
        b.bias.copy_(a.bias)
    assert len(old.blocks)==2
    for j,b in enumerate(net.blocks):
        if j>=2:
            for layer in (b.proj,b.ff[-1]):
                layer.weight.zero_()
                layer.bias.zero_()
            continue
        a=old.blocks[j]
        norm(a.qkv[0],b.qkv[0])
        norm(a.ff[0],b.ff[0])
        qkv=a.qkv[1].weight.reshape(3,4,16,64).repeat(1,2,2,4)/4
        bias=a.qkv[1].bias.reshape(3,4,16).repeat(1,2,2)
        qkv[:2].mul_(2**(-0.25))
        bias[:2].mul_(2**(-0.25))
        b.qkv[1].weight.copy_(qkv.reshape(768,256))
        b.qkv[1].bias.copy_(bias.flatten())
        b.proj.weight.copy_(a.proj.weight.reshape(64,4,16).repeat(4,2,2).reshape(256,256)/4)
        b.proj.bias.copy_(a.proj.bias.repeat(4))
        b.ff[1].weight[:192].copy_(a.ff[1].weight.repeat(1,4)/4)
        b.ff[1].bias[:192].copy_(a.ff[1].bias)
        b.ff[3].weight.zero_()
        b.ff[3].weight[:,:192].copy_(a.ff[3].weight.repeat(4,1))
        b.ff[3].bias.copy_(a.ff[3].bias.repeat(4))
    for attr in ('affinity','ident','public','menu','interaction','window','effect'):
        getattr(net,attr).load_state_dict(getattr(old,attr).state_dict())


def branch(parent,dest,n):
    torch.manual_seed(842123)
    path=parent/f'{n}.pt'
    old=actor(path)
    assert type(old) is Window
    ck=read(path)
    net=Wide(ck['state']['joint_width'])
    expand(old,net)
    params=list(net.parameters())
    index=next(i for i,p in enumerate(params) if p is net.affinity.weight)
    groups=ck['optimizer']['param_groups']
    # Widened parameters start with fresh Adam moments. Preserve moments of
    # unchanged policy heads and the existing optimizer group hyperparameters.
    shift=index-len(groups[0]['params'])
    assert shift>0
    state=ck['optimizer']['state']
    ck['optimizer']['state']={i+shift:v for i,v in state.items() if i>=index-shift}
    for group in groups[1:]:
        group['params']=[i+shift for i in group['params']]
    groups[0].update(params=list(range(index)),lr=0.00001)
    assert sum((g['params'] for g in groups),[])==list(range(len(params)))
    ck['model']=net.state_dict()
    ck['state'].update(wide_since=n,wide_width=256,wide_heads=8,wide_ff=1024,wide_layers=6)
    fork(parent,dest,n,1.)
    atomic(dest/'assigned-roles.json',schedule(parent,n,50000))
    cfg=json.loads((dest/'config.json').read_text())
    cfg.update(arm='wide',arm_start=n,expansion_seed=842123,wide_width=256,wide_heads=8,
               wide_ff=1024,wide_layers=6,parameters=sum(p.numel() for p in params),
               schedule_hash=digest(dest/'assigned-roles.json'),
               optimizer_rates=[g['lr'] for g in groups],fresh_backbone_moments=True)
    atomic(dest/'config.json',cfg)
    atomic(dest/'latest.pt',ck)
    print(cfg['parameters'])


if __name__=='__main__':
    p=argparse.ArgumentParser()
    for name in ('parent','dest'):
        p.add_argument(name,type=Path)
    p.add_argument('--n',type=int,default=250000)
    branch(**vars(p.parse_args()))
