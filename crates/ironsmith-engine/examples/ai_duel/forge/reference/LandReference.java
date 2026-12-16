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

public class LandReference extends Reference {
    static final String[] names={"Plains","Island","Swamp","Mountain","Forest"};
    static Card land(Player p,int i){
        String name=names[i];
        var rules=CardRules.fromScript(List.of("Name:"+name,"ManaCost:no cost","Types:Basic Land "+name,"Oracle:"));
        return Card.fromPaperCard(new PaperCard(rules,"TST",CardRarity.Common),p);
    }
    static Card spell(Player p,int i){
        var rules=CardRules.fromScript(List.of("Name:Scout","ManaCost:"+"WUBRG".charAt(i),"Types:Creature","PT:1/1","Oracle:Scout."));
        return Card.fromPaperCard(new PaperCard(rules,"TST",CardRarity.Common),p);
    }
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        for(String type:names) CardType.Constant.BASIC_TYPES.add(type);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                for(int board:new int[]{0,1,2,4,6}) for(int offset=0;offset<5;offset++) for(int color:new int[]{-1,0,1,2,3,4}){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Lands"));
                    var p=game.getPlayers().get(0);
                    var ai=((PlayerControllerAi)p.getController()).getAi();
                    var lands=new ArrayList<Card>();
                    for(int j=0;j<board;j++) lands.add(land(p,j%5));
                    p.getZone(ZoneType.Battlefield).setCards(lands);
                    var cards=new ArrayList<Card>();
                    for(int i:new int[]{4,0,3,1,2}) cards.add(land(p,(i+offset)%5));
                    if(color>=0) cards.add(spell(p,color));
                    p.getZone(ZoneType.Hand).setCards(cards);
                    for(int phase:new int[]{1,2}){
                        game.getPhaseHandler().devModeSet(phase==1?PhaseType.MAIN1:PhaseType.MAIN2,p,false,board*2+1);
                        MyRandom.setRandom(new Random(7));
                        var choice=ai.chooseSpellAbilityToPlay();
                        String action=choice==null||choice.isEmpty()?"pass":choice.get(0).getHostCard().getName();
                        out.printf("%s %d %d %d %d %s%n",name,board,offset,color,phase,action);
                    }
                }
            }
        }
    }
}
