"""Pure self-play opponent selection. Frozen policies use greedy legal actions."""
import json,os,sys,shutil
from pathlib import Path
import numpy as np
from scratch import ROOT,read,atomic,digest,actor


def pick(state):
    pool=state['population']
    names=sorted(pool)
    loss=np.array([(pool[n]['loss']+32)/(pool[n]['games']+64) for n in names])
    priority=loss**3
    prob=.20/len(names)+.80*priority/priority.sum()
    rng=np.random.default_rng([866931,state['cursor']])
    i=int(rng.choice(len(names),p=prob))
    return names[i],float(prob[i])


def account(state,name,games):
    row=state['population'][name]
    n=0
    loss=0.
    for g in games:
        if g['error'] or 'effect' not in g['roles']:continue
        assert sorted(g['roles'])==['effect','live']
        n+=1
        loss+=.5 if g['winner'] is None else float(g['winner']==g['roles'].index('effect'))
    decay=.5**(n/512)
    row['loss']=row['loss']*decay+loss
    row['games']=row['games']*decay+n
    row['total']+=n
    return dict(opponent=name,matches=n,loss=loss)


def start(dest):
    src=ROOT/'wide400'
    snap=src/'375000.pt'
    ck=read(snap)
    state=ck['state']
    assert state['done']==375000 and state['league']
    files={'reference':src/'effect.pt',**{str(k):src/f'{k}.pt' for k in (200000,250000,300000,350000,375000)},
           **{b:ROOT/b/'300000.pt' for b in ('combat300','aux300','control300')}}
    assert digest(files['reference'])==state['challenger']
    assert all(read(p)['state']['cards']==state['cards'] for p in files.values())
    for p in files.values():actor(p)
    dest.mkdir(exist_ok=False)
    for f in ('actor','pilot.json','pool.json','validation.jsonl.gz','source.diff','assigned-roles.json','0.pt','effect.pt','375000.pt','300000.pt'):
        os.link(src/f,dest/f)
    for f in Path(__file__).parent.glob('scratch*.py'):
        shutil.copy2(f,dest/f.name)
    state['population']={}
    for n,p in files.items():
        folder=dest/'population'/n
        folder.mkdir(parents=True)
        os.link(p,folder/p.name)
        state['population'][n]=dict(path=str((folder/p.name).relative_to(dest)),sha=digest(p),games=0,loss=0,total=0)
    state['snapshot_every']=5000
    cfg=json.loads((src/'config.json').read_text())
    cfg.update(parent=str(snap),parent_hash=digest(snap),population=state['population'],
               roles_hash=digest(dest/'assigned-roles.json'),selection='one greedy opponent per batch, 80% cubic smoothed loss + 20% uniform',limit=400000)
    cfg['hashes'].update({f.name:digest(f) for f in dest.glob('scratch*.py')})
    atomic(dest/'config.json',cfg)
    atomic(dest/'latest.pt',ck)
    atomic(dest/'history.json',state['history'])
    print(state['cursor'],pick(state))


if __name__=='__main__':start(Path(sys.argv[1]))
