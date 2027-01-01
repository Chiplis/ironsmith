"""Two combat phases on public information. Keep base policy for uncertain lines."""
from itertools import product
from functools import lru_cache
from pathlib import Path
import os,torch
from scratch import actor, read, digest, atomic
from scratch_priority import PriorityLondon
from scratch_plan import units, can_block, exchange


@lru_cache(8192)
def clash(a,b):
    return exchange(a,b)


def resolve(team,defenders,life,hp,locked=False,focus=None):
    menus=[]
    for a in team:
        fixed=[v for v in defenders if locked and v.link==a.i]
        if len(fixed)>1:
            raise OverflowError
        options=[None]
        for b in defenders:
            if locked and b.link:
                continue
            if focus and (a.i<focus[0] or (a.i==focus[0] and b.i<focus[1])):
                continue
            if can_block(a,b):
                options.append(b)
        menus.append(fixed or options)
    for blocks in product(*menus):
        ids=[v.i for v in blocks if v]
        if len(ids)!=len(set(ids)):
            continue
        dead=set()
        l,h=life,hp
        took=False
        for a,b in zip(team,blocks):
            da,db,ga,gb=clash(a,b)
            l+=ga
            h+=gb
            if da:
                dead.add(a.i)
            if db and b:
                dead.add(b.i)
            if b and focus==(a.i,b.i):
                took=True
        yield l,h,dead,took


@lru_cache(32768)
def reply(team,defenders,life,hp):
    # A return swing is decisive only if every available block loses.
    if sum(u.p*(1+u.flags[3]) for u in team)<hp:
        return False
    for l,h,_,_ in resolve(team,defenders,life,hp):
        if h>0 or l<=0:
            return False
    return True


def choose(ids,x):
    pick=((ids[:,0]==6)&((x[:,15]+x[:,17])>0)).nonzero()[0]
    if len(pick)!=1:
        return None
    j=pick[0]
    defending=bool(x[j,17])
    obj,other=map(int,ids[j,2:4])
    own,foe=units(ids,x)
    life,hp=[round(float(x[0,i])*20) for i in (2,12)]
    if defending:
        own,foe,life,hp=foe,own,hp,life
    if len(own)+len(foe)>8 or any(u.flags[9] for u in own+foe):
        return None
    available=[u for u in own if (u.attacking if defending else not u.tapped and (not u.sick or u.flags[8]))]
    if not any(u.i==(other if defending else obj) for u in available):
        return None
    if defending and any(v.link==other for v in foe):
        return None
    choices=[(True,) if defending or u.prior else (False,) if u.i<obj else (True,False) for u in available]
    best=[-2,-2]
    for moves in product(*choices):
        team=[u for u,y in zip(available,moves) if y]
        tapped={u.i for u in team if not u.flags[7]}
        worst=1
        focus=(other,obj) if defending else None
        for l,h,dead,took in resolve(team,foe,life,hp,defending,focus):
            if l<=0 or h<=0:
                result=int(h<=0)-int(l<=0)
            else:
                right=tuple(u._replace(tapped=False,link=0) for u in foe if u.i not in dead)
                left=tuple(u for u in own if u.i not in dead and u.i not in tapped and not u.tapped)
                result=-int(reply(right,left,h,l))
            if defending:
                best[int(took)]=max(best[int(took)],-result)
            else:
                worst=min(worst,result)
                if worst==-1:
                    break
        if not defending:
            action=int(any(u.i==obj for u in team))
            best[action]=max(best[action],worst)
    if min(best)==-2 or best[0]==best[1]:
        return None
    return int(best[1]>best[0])


class Return(PriorityLondon):
    def forward(self,ids,x,phase):
        y,v=super().forward(ids,x,phase)
        mask=(ids[:,:,0]==6)&((x[:,:,15]+x[:,:,17])>0)
        for i in torch.where(mask.any(1))[0].tolist():
            try:
                k=choose(ids[i].numpy(),x[i].numpy())
            except OverflowError:
                continue
            if k is not None:
                slots=torch.where(ids[i,:,0]==6)[0]
                assert len(slots)==2
                y[i,slots[k]]=y[i,slots].max()+1
        return y,v


def build(source,dest):
    path=source/'effect.pt'
    ck=read(path)
    assert 'priority_fit' in ck
    ck['return_search']=dict(parent=digest(path),max_units=8)
    dest.mkdir(exist_ok=False)
    for name in ('actor','pool.json','pilot.json','0.pt','validation.jsonl.gz'):
        os.link(source/name,dest/name)
    (dest/'matched').mkdir()
    os.link(path,dest/'matched/effect.pt')
    atomic(dest/'config.json',ck['return_search'])
    atomic(dest/'effect.pt',ck)
    os.link(dest/'effect.pt',dest/'latest.pt')
    actor(dest/'effect.pt')


if __name__=='__main__':
    import sys
    build(*map(Path,sys.argv[1:]))
