"""Limit the deviation policy to one override per player per game."""
import os,sys
import torch
import scratch as s
base=s.play


class Once(s.Arena):
    def __init__(self,*args):
        super().__init__(*args)
        assert not self.training
        self.used=set()

    def predict(self,requests):
        if not hasattr(self.net,'vote'):
            return super().predict(requests)
        live=[(key,seat) for _,_,key,seat,_ in requests if self.roles[key][seat]=='live']
        assert len(set(live))==len(live)
        self.net.eligible=[pair not in self.used for pair in live]
        self.net.changed=[]
        try:
            super().predict(requests)
            for i in self.net.changed:
                assert live[i] not in self.used
                self.used.add(live[i])
        finally:
            del self.net.eligible
            del self.net.changed


def play(*a,**kw):
    games,server,t=base(*a,**kw,arena=Once)
    print('interventions',len(server.used),flush=True)
    return games,server,t


if __name__=='__main__':
    torch.set_num_threads(1)
    s.play=play
    src=s.ROOT/'prefer375'
    dest=s.ROOT/'once375'
    dest.mkdir(exist_ok=False)
    for name in ['actor','pool.json','pilot.json','0.pt','validation.jsonl.gz','375000.pt','effect.pt','latest.pt']:
        os.link(src/name,dest/name)
    s.atomic(dest/'config.json',dict(parent=s.digest(src/'effect.pt'),max_per_player=1))
    for opp in ['375000','ui']:
        s.evaluate(dest,'effect',opp,512,7)
