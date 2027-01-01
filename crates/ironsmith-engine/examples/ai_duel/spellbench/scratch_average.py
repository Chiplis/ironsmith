"""Uniform weight averaging of contiguous self-play snapshots on one trajectory."""
from pathlib import Path
import sys,os
import torch
from scratch import read,actor,atomic,digest


def average(src,dest,first,last):
    torch.set_num_threads(1)
    files=[src/f'{i}.pt' for i in range(first,last+1,5000)]
    assert 300000<=first<last<=400000 and files[-1].stem==str(last)
    ck=read(files[-1])
    ck.pop('optimizer')
    state=ck['state']
    assert state['done']==last
    total={k:v.double() for k,v in ck['model'].items()}
    for path in files[:-1]:
        data=read(path)
        assert data['state']['cards']==state['cards'] and data['state']['done']==int(path.stem)
        assert data['model'].keys()==total.keys()
        for k,v in data['model'].items():
            assert v.shape==total[k].shape and v.is_floating_point() and v.isfinite().all()
            total[k]+=v.double()
    for k,v in total.items():
        ck['model'][k].copy_(v/len(files))
    cfg=dict(source=str(src),snapshots={p.name:digest(p) for p in files},method='uniform parameter mean')
    ck['averaged']=cfg
    dest.mkdir(exist_ok=False)
    for f in ('actor','pool.json','pilot.json','validation.jsonl.gz','0.pt','375000.pt'):
        os.link(src/f,dest/f)
    atomic(dest/'config.json',cfg)
    atomic(dest/'latest.pt',ck)
    os.link(dest/'latest.pt',dest/f'{last}.pt')
    actor(dest/'latest.pt')


if __name__=='__main__':average(Path(sys.argv[1]),Path(sys.argv[2]),int(sys.argv[3]),int(sys.argv[4]))
