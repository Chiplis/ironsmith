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

public class SweepNumberReference extends Reference {
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){

            for(int seats=2;seats<=4;seats++){
                var entries=new ArrayList<forge.game.player.RegisteredPlayer>();
                for(int i=0;i<seats;i++)entries.add(registered("P"+i));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Sweep"));
                for(int seat=0;seat<seats;seat++){
                    var p=game.getPlayers().get(seat);
                    var host=fixture(p,false,0,0,"");
                    p.getZone(ZoneType.Hand).setCards(List.of(host));
                    host.setType(CardType.parse("Sorcery",false));
                    var options=new ArrayList<forge.game.spellability.SpellAbility>();
                    for(String logic:List.of("SweepCreatures | Max$ 10","SweepCreatures | Max$ 13","Damnation | ValidTgts$ Opponent","HighestLoseLife","LowestLoseLife")){
                        var sa=forge.game.ability.AbilityFactory.getAbility("SP$ ChooseNumber | AILogic$ "+logic+" | Min$ 0 | Cost$ 1 | SpellDescription$ Choose",host);
                        sa.setActivatingPlayer(p);
                        options.add(sa);
                    }
                    for(int own:new int[]{0,2,4,7,10,13})for(int count:new int[]{0,1,2,5,8,14}){
                        for(int i=0;i<seats;i++){
                            var who=game.getPlayers().get(i);
                            var cards=new ArrayList<Card>();
                            int size=i==seat?own:i==(seat+1)%seats?count:(count+3*i)%12;
                            int power=i==seat?4:(i+1);
                            for(int j=0;j<size;j++)cards.add(fixture(who,false,power,power,""));
                            who.getZone(ZoneType.Battlefield).setCards(cards);
                        }
                        for(int phase=0;phase<=1;phase++){
                            game.getPhaseHandler().devModeSet(phase==0?PhaseType.MAIN1:PhaseType.MAIN2,p,false,7);
                            for(int pressure=0;pressure<3;pressure++){
                                p.setLifeLostThisTurn(pressure==1?1:0);
                                p.setLifeLostLastTurn(pressure==2?1:0);
                                var result=new StringBuilder();
                                for(var sa:options){
                                    MyRandom.setRandom(new Random(pressure==0?4096:7));
                                    var answer=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                                    int choice=!answer.willingToPlay()?-1:sa.usesTargeting()?game.getPlayers().indexOf(sa.getTargets().getFirstTargetedPlayer()):1;
                                    result.append(" ").append(choice);
                                }
                                out.printf("%d %d %d %d %d %d%s%n",seats,seat,own,count,phase,pressure,result);
                            }
                        }
                    }
                }
            }
        }
    }
}
