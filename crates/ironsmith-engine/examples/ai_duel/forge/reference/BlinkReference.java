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

public class BlinkReference extends Reference {
    static Card source(Player p,boolean instant) {
        var d=CardRules.fromScript(List.of("Name:Reset","ManaCost:2","Types:"+(instant?"Instant":"Sorcery"),
            "A:SP$ ChangeZone | Origin$ Battlefield | Destination$ Exile | ValidTgts$ Permanent.YouCtrl | RememberChanged$ True | SubAbility$ DBReturn | SpellDescription$ Exile.",
            "SVar:DBReturn:DB$ ChangeZone | Defined$ Remembered | Origin$ Exile | Destination$ Battlefield | SpellDescription$ Return.",
            "Oracle:Exile."));
        return Card.fromPaperCard(new PaperCard(d,"TST",CardRarity.Common),p);
    }
    static Card target(Player p,char ch){
        if(Character.isDigit(ch)){
            Card c=ProliferateReference.entity(p,2);
            c.setCounters(forge.game.card.CounterEnumType.LOYALTY,ch-'0');
            return c;
        }
        var c=CurveReference.card(p,ch=='A'?5:3);
        var minus=forge.game.card.CounterEnumType.M1M1;
        if(ch=='A'||ch=='B')c.setCounters(minus,1);
        if(ch=='C')c.setCounters(forge.game.card.CounterEnumType.P1P1,1);
        return c;
    }
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Blink"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                for(int instant:new int[]{0,1}){
                    var host=source(p,instant==1);
                    p.getZone(ZoneType.Hand).setCards(List.of(host));
                    var sa=host.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    for(String pattern:List.of("-","1","2","3","21","12","A","B","C","D","BA","1A","B2","2AC")){
                        var board=new ArrayList<Card>();
                        if(!pattern.equals("-"))for(char c:pattern.toCharArray())board.add(target(p,c));
                        p.getZone(ZoneType.Battlefield).setCards(board);
                        for(int window:new int[]{0,1,2,3,4}){
                            if(instant==0&&window>1)continue;
                            var phase=window==0?PhaseType.MAIN1:window<=2?PhaseType.MAIN2:window==3?PhaseType.END_OF_TURN:PhaseType.UPKEEP;
                            game.getPhaseHandler().devModeSet(phase,window<=1?p:q,false,8);
                            for(int seed:new int[]{0,2,7,18,44,100,250}){
                                MyRandom.setRandom(new Random(seed));
                                sa.resetTargets();
                                var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                                out.printf("%s %d %s %d %d %d%n",name,instant,pattern,window,seed,
                                    result.willingToPlay()?board.indexOf(sa.getTargets().getFirstTargetedCard()):-1);
                            }
                        }
                    }
                }
            }
        }
    }
}
