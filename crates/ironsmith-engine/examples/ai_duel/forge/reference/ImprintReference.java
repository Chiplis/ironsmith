// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class ImprintReference extends Reference {
    static Card source(Player p) {
        var rules=CardRules.fromScript(List.of("Name:Source","Types:Creature","ManaCost:3","PT:3/2",
            "A:AB$ ChangeZone | Cost$ 0 | Origin$ Battlefield,Graveyard | Destination$ Exile | ValidTgts$ Card | SpellDescription$ Exile.","Oracle:Exile."));
        return Card.fromPaperCard(new PaperCard(rules,"TST",CardRarity.Common),p);
    }
    static List<Card> cards(Player p, String pattern, boolean basics) {
        var list=new ArrayList<Card>();
        for(char c:pattern.toCharArray()){
            if(c=='-') continue;
            if(basics || c<='5') list.add(basics ? LandReference.land(p,c-'0') : CurveReference.card(p,c-'0'));
            else {
                var rules=CardRules.fromScript(List.of("Name:Relic"+c,"Types:Artifact","ManaCost:"+c,"Oracle:Relic."));
                list.add(Card.fromPaperCard(new PaperCard(rules,"TST",CardRarity.Common),p));
            }
        }
        return list;
    }
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        for(String type:LandReference.names)CardType.Constant.BASIC_TYPES.add(type);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        profile="Default";
        var entries=List.of(registered("A"),registered("B"),registered("C"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Exile"));
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        var r=game.getPlayers().get(2);
        var host=source(p);
        var sa=host.getSpellAbilities().stream().filter(x->x.getApi()==forge.game.ability.ApiType.ChangeZone).findFirst().orElseThrow();
        sa.setActivatingPlayer(p);
        try(var out=new PrintWriter(args[1])){
            for(boolean lens:new boolean[]{true,false}){
                var groups=lens ? List.of("-","0","44","12","411","443322","4400111","44333000","11444","01234","44321")
                                : List.of("-","1","4","6","8","215","376","41","786","1246");
                var zone=lens ? ZoneType.Battlefield : ZoneType.Graveyard;
                for(String a:groups)for(String b:groups)for(String c:lens?List.of("-","44","2"):List.of("-","5","6")){
                    var self=cards(p,a,lens);
                    var other=cards(q,b,lens);
                    var third=cards(r,c,lens);
                    var field=new ArrayList<Card>();
                    if(lens)field.addAll(self);
                    field.add(host);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    if(!lens)p.getZone(zone).setCards(self);
                    q.getZone(zone).setCards(other);
                    r.getZone(zone).setCards(third);
                    var all=new ArrayList<>(self);
                    all.addAll(other);
                    all.addAll(third);
                    for(int variant=0;variant<(lens?2:4);variant++){
                        game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,5);
                        game.getPhaseHandler().setCombat(new Combat(p));
                        if(lens){
                            for(int i=0;i<self.size();i++)self.get(i).setTapped(variant==1 && i%2==1);
                        }else{
                            p.setLife(variant>=2?5:6,null);
                            if(variant%2==1)game.getCombat().addAttacker(host,q);
                        }
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(7));
                        boolean use=lens ? SpecialCardAi.ExtraplanarLens.consider(p,sa) : SpecialCardAi.DeathgorgeScavenger.consider(p,sa);
                        int pos=use?all.indexOf(sa.getTargets().getTargetCards().getFirst()):-1;
                        if(use && pos<0)throw new AssertionError();
                        out.printf("%s %s %s %s %d %d%n",lens?"L":"S",a,b,c,variant,pos);
                    }
                }
            }
        }
    }
}
