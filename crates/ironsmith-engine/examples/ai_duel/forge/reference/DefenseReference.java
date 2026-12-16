// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.ability.AbilityFactory;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class DefenseReference extends Reference {
    static List<Card> group(Player p,String chars) {
        var cards=new ArrayList<Card>();
        for(char c:chars.toCharArray()){
            if(c=='-')continue;
            int n=Character.isDigit(c)?c-'0':1;
            var card=fixture(p,false,n,n,switch(c){
                case 'F','T' -> "Flying";
                case 'R' -> "Reach";
                default -> "";
            });
            card.setTapped(c=='T');
            cards.add(card);
        }
        return cards;
    }
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                var players=List.of(registered("A"),registered("B"),registered("C"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(players,rules,new Match(rules,players,"Defense"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var r=game.getPlayers().get(2);
                var host=fixture(q,false,6,6,"Flying");
                var effect=AbilityFactory.getAbility("DB$ Sacrifice | SacValid$ Creature | Amount$ 1 | AILogic$ DesecrationDemon", host);
                effect.setActivatingPlayer(q);
                q.getZone(ZoneType.Battlefield).setCards(List.of(host));
                for(String army:List.of("1","1F","R","T","3T1","31","4F2R")){
                    var cards=group(p,army);
                    p.getZone(ZoneType.Battlefield).setCards(cards);
                    for(int life:new int[]{1,6,7,20})for(int variant=0;variant<4;variant++){
                        p.setLife(life,null);
                        game.getPhaseHandler().devModeSet(PhaseType.COMBAT_BEGIN,variant==1?p:q,false,8);
                        host.setTapped(variant==2);
                        host.setSickness(variant==3);
                        MyRandom.setRandom(new Random(7));
                        boolean accept=SpecialCardAi.DesecrationDemon.considerSacrificingCreature(p,effect);
                        out.printf("D %s %s %d %d %d%n",name,army,life,variant,accept?1:0);
                    }
                }
                var source=fixture(p,false,1,2,"");
                var exile=AbilityFactory.getAbility("DB$ ChangeZone | Origin$ Battlefield,Graveyard | Destination$ Exile | ValidTgts$ Creature.Other | TargetMin$ 0 | TargetMax$ 1 | TgtZone$ Battlefield,Graveyard | AILogic$ SaviorOfOllenbock",source);
                exile.setActivatingPlayer(p);
                game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,8);
                p.getZone(ZoneType.Battlefield).setCards(List.of(source));
                for(String grave:List.of("-","4","21","15"))for(String first:List.of("-","2","16","32"))for(String second:List.of("-","4")){
                    var mine=group(p,grave);
                    var a=group(q,first);
                    var b=group(r,second);
                    p.getZone(ZoneType.Graveyard).setCards(mine);
                    q.getZone(ZoneType.Battlefield).setCards(a);
                    r.getZone(ZoneType.Battlefield).setCards(b);
                    var all=new ArrayList<>(mine);
                    all.addAll(a);
                    all.addAll(b);
                    for(int life:new int[]{3,4,5,7,20})for(int loss=0;loss<3;loss++){
                        p.setLife(life,null);
                        p.setLifeLostThisTurn(loss==1?2:0);
                        p.setLifeLostLastTurn(loss==2?2:0);
                        MyRandom.setRandom(new Random(7));
                        exile.resetTargets();
                        SpecialCardAi.SaviorOfOllenbock.consider(p,exile);
                        int index=all.indexOf(exile.getTargets().getFirstTargetedCard());
                        out.printf("S %s %s %s %s %d %d %d%n",name,grave,first,second,life,loss,index);
                    }
                }
            }
        }
    }
}
