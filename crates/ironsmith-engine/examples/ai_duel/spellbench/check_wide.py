"""Measure function drift of an expanded model on matched public observations."""
from scratch import *
import sys,gzip
torch.set_num_threads(1)
a,b=map(Path,sys.argv[1:])
assert digest(a/'assigned-roles.json')==digest(b/'assigned-roles.json')
old,new=actor(a/'250000.pt'),actor(b/'latest.pt')
cards=read(a/'250000.pt')['state']['cards']
with gzip.open(a/'validation.jsonl.gz','rt') as f:
    data=[encode(o,h,cards) for _,o,h,k in map(json.loads,f)]
data.sort(key=lambda r:len(r[0]))
error=drift=diff=0
with torch.no_grad():
    for start in range(0,len(data),32):
        batch=pack(data[start:start+32],'cpu')
        y,v=old(*batch)
        z,u=new(*batch)
        error=max(error,(y-z).abs().max().item())
        drift=max(drift,(v-u).abs().max().item())
        diff+=int((z.argmax(1)!=y.argmax(1)).sum())
print(dict(positions=len(data),max_logit_error=error,max_value_error=drift,changed_actions=diff))
assert error<1e-3 and drift<1e-4
