// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class CurveReference extends Reference {
    static Card card(Player p,int type) {
        if(type==0) return LandReference.land(p,4);
        var lines=new ArrayList<>(List.of("Name:Threat"+type,"ManaCost:"+type,"Types:Creature",
            "PT:"+type+"/"+type,"Oracle:Threat."));
        if(type==3) lines.add("K:Haste");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                for(String deck:List.of("0012345001205","0005332011204","0011111000000","0000001000000","0024555003011","0112334000500")){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Curve"));
                    var p=game.getPlayers().get(0);
                    var ai=((PlayerControllerAi)p.getController()).getAi();
                    var hand=new ArrayList<Card>();
                    var field=new ArrayList<Card>();
                    for(int i=0;i<6;i++) hand.add(card(p,deck.charAt(i)-'0'));
                    MyRandom.setRandom(new Random(7));
                    for(int turn=1;turn<=7;turn++){
                        p.resetLandsPlayedThisTurn();
                        hand.add(card(p,deck.charAt(turn+5)-'0'));
                        for(var c:field) { c.setTapped(false); c.setSickness(false); }
                        for(int phase:new int[]{1,2}){
                            game.getPhaseHandler().devModeSet(phase==1?PhaseType.MAIN1:PhaseType.MAIN2,p,false,2*turn-1);
                            var line=new StringBuilder();
                            for(int n=0;n<16;n++){
                                p.getZone(ZoneType.Hand).setCards(hand);
                                p.getZone(ZoneType.Battlefield).setCards(field);
                                var choice=ai.chooseSpellAbilityToPlay();
                                if(choice==null||choice.isEmpty()) break;
                                var c=choice.get(0).getHostCard();
                                if(!hand.remove(c)) throw new AssertionError(c);
                                if(c.isLand()) p.addLandPlayedThisTurn();
                                else {
                                    int cost=c.getCMC();
                                    for(var l:field) if(l.isLand()&&!l.isTapped()&&cost>0){
                                        l.setTapped(true); cost--;
                                    }
                                    if(cost!=0) throw new AssertionError("unpayable "+c);
                                }
                                line.append(c.getCMC());
                                c.setSickness(true);
                                field.add(c);
                            }
                            out.printf("%s %s %d %d %s%n",name,deck,turn,phase,line.length()==0?"-":line.toString());
                        }
                    }
                }
            }
        }
    }
}
