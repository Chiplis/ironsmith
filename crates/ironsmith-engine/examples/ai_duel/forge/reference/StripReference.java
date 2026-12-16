// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class StripReference extends Reference {
    static Card land(forge.game.player.Player p,String name,String logic){
        var lines=new ArrayList<>(List.of("Name:"+name,"ManaCost:no cost","Types:Land","A:AB$ Mana | Cost$ T | Produced$ C | SpellDescription$ Add C.","Oracle:Land."));
        if(logic!=null)lines.add("A:AB$ Destroy | Cost$ T Sac<1/CARDNAME> | AILogic$ "+logic+" | ValidTgts$ Land | SpellDescription$ Destroy target land.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        for(String type:LandReference.names)CardType.Constant.BASIC_TYPES.add(type);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(String mode:new String[]{"Default","Reckless","Cautious","Experimental"}){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Land removal"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                for(String logic:new String[]{"LandForLand","GhostQuarter"}){
                    var source=land(p,"Exchange",logic);
                    var sa=source.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.Destroy).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    for(int mine:new int[]{1,3,4,6,8})for(int spare=0;spare<=1;spare++){
                        var field=new ArrayList<Card>();
                        field.add(source);
                        for(int i=1;i<mine;i++)field.add(LandReference.land(p,4));
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        p.getZone(ZoneType.Hand).setCards(spare==0?List.of():List.of(LandReference.land(p,4)));
                        for(String pattern:new String[]{"4","44","444","4444","44444","441","4441","11144","4410","444x"}){
                            var lands=new ArrayList<Card>();
                            for(char x:pattern.toCharArray())lands.add(x=='x'?land(q,"Special",null):LandReference.land(q,x-'0'));
                            q.getZone(ZoneType.Battlefield).setCards(lands);
                            for(int phase=0;phase<4;phase++){
                                game.getPhaseHandler().devModeSet(phase>=2?PhaseType.END_OF_TURN:PhaseType.MAIN2,phase==0?p:q,false,8);
                                q.resetLandsPlayedThisTurn();
                                if(phase==3)q.addLandPlayedThisTurn();
                                sa.resetTargets();
                                MyRandom.setRandom(new Random(7));
                                var answer=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                                out.printf("%s %s %d %d %s %d %s%n",mode,logic,mine,spare,pattern,phase,
                                    answer.willingToPlay()?sa.getTargets().getTargetCards().getFirst().getName():answer.decision().name());
                            }
                        }
                    }
                }
            }
        }
    }
}
