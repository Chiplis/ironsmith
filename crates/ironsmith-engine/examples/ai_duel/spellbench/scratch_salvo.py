"""Measure whole attack plans against the learned sequential policy in self-play."""
from collections import defaultdict
from functools import partial
from pathlib import Path
import gzip, json, os, random, argparse
import torch
from scratch import Arena, actor, read, play, schedule, digest, atomic
from scratch_pairs import category, fingerprint, outcome


class Plans(Arena):
    def __init__(self,*args,plans=None):
        super().__init__(*args)
        self.plans = plans or {}
        self.groups = defaultdict(list)
        self.changed = set()

    def predict(self, requests):
        active = []
        for req in requests:
            conn,hist,key,s,(obs,row) = req
            idx = len(self.samples[key])
            if key in self.plans:
                prefix,group,move = self.plans[key]
                start = group[0][0]
                if idx < start + len(group):
                    seat,k,_ = prefix[idx]
                    assert seat==s
                    if idx >= start:
                        assert category(obs) in ('contested','open')
                        if idx == start:
                            assert fingerprint(row)==group[0][-1]
                        if k!=move:
                            self.changed.add(key)
                        k=move
                    ids,x,_,offset,n=row
                    assert 0<=k<n
                    hist[s].append((ids[offset+k,1],x[offset+k].copy()))
                    self.samples[key].append((s,k,None))
                    conn.sendall(bytes([k]))
                    continue
            elif category(obs) in ('contested','open'):
                groups=self.groups[key]
                if not groups or groups[-1][-1][0]!=idx-1 or groups[-1][-1][1]!=s:
                    groups.append([])
                groups[-1].append((idx,s,obs,[(int(n),f.tolist()) for n,f in hist[s][-6:]],fingerprint(row)))
            active.append(req)
        if active:
            super().predict(active)


def collect(source,dest,rounds,workers,base):
    dest.mkdir(exist_ok=True)
    path=source/'effect.pt'
    cfg=dict(parent=digest(path),actor=digest(source/'actor'),base=base)
    if (dest/'config.json').exists():
        assert json.loads((dest/'config.json').read_text())==cfg
    else:
        atomic(dest/'config.json',cfg)
    net=actor(path)
    cards=read(path)['state']['cards']
    for r in range(rounds):
        out=dest/f'{r:04}.json.gz'
        if (dest/'PAUSE').exists():
            break
        if out.exists():
            continue
        jobs=[[base+r*128+2*i,p] for i,(_,p) in enumerate(schedule(8,base+r,1))]
        roles={k:['live']*2 for k,_ in jobs}
        def run(tasks,plans=None):
            return play(source,net,cards,tasks,roles,{},workers,False,partial(Plans,plans=plans))
        games,srv,t=run(jobs)
        info={g['seed']:g for g in games}
        errors=[g for g in games if g['error']]
        records=[]
        for move in (0,1):
            plans={}
            for key,p in jobs:
                if info[key]['error']:
                    continue
                groups=[g for g in srv.groups[key] if len(g)>=2 and
                        any(srv.samples[key][z[0]][1]!=move for z in g)]
                if groups:
                    plans[key]=(srv.samples[key],random.Random(key+move).choice(groups),move)
            if not plans:
                continue
            alternatives,alt,t2=run([j for j in jobs if j[0] in plans],plans)
            t['collection']+=t2['collection']
            for g in alternatives:
                if g['error']:
                    errors.append(g)
                    continue
                k=g['seed']
                assert k in alt.changed
                prefix,group,_=plans[k]
                i,s,obs,hist,signature=group[0]
                records.append(dict(seed=k,pair=g['pair'],index=i,seat=s,obs=obs,hist=hist,
                                    hash=signature,move=move,old=[prefix[z[0]][1] for z in group],
                                    outcomes=[outcome(info[k],s),outcome(g,s)]))
        stats=dict(round=r,seconds=t['collection'],baseline=len(games),errors=len(errors),
                   branches=len(records),changes=sum(z['outcomes'][0]!=z['outcomes'][1] for z in records))
        with gzip.open(out.with_suffix('.tmp'),'wt',compresslevel=2) as f:
            json.dump(dict(games=games,errors=errors,records=records,stats=stats),f)
        os.replace(out.with_suffix('.tmp'),out)
        print(json.dumps(stats),flush=True)


if __name__=='__main__':
    torch.set_num_threads(1)
    p=argparse.ArgumentParser()
    for name in ('source','dest'):
        p.add_argument(name,type=Path)
    p.add_argument('--rounds',type=int,default=64)
    p.add_argument('--workers',type=int,default=6)
    p.add_argument('--base',type=int,default=1390000000)
    collect(**vars(p.parse_args()))
