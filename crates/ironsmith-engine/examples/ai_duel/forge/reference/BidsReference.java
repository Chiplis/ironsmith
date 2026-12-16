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

public class BidsReference extends Reference {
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

            String[] logic={"HighestLoseLife","LowestLoseLife","Damnation","SweepCreatures","SweepCreatures","Vermin","DigACard","OptionalDraw"};
            for(int seats=2;seats<=4;seats++){
                var entries=new ArrayList<forge.game.player.RegisteredPlayer>();
                for(int i=0;i<seats;i++)entries.add(registered("P"+i));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Bids"));
                for(int seat=0;seat<seats;seat++){
                    var p=game.getPlayers().get(seat);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,7);
                    var source=fixture(p,false,0,0,"");
                    source.setType(CardType.parse("Sorcery",false));
                    for(int k:new int[]{0,1,4,8,12,15}){
                        for(int i=0;i<seats;i++){
                            var who=game.getPlayers().get(i);
                            var cards=new ArrayList<Card>();
                            int count=i==seat?k/2:(k+3*i)%16;
                            for(int j=0;j<count;j++)cards.add(fixture(who,i==seat&&j%2==0,2,2,""));
                            who.getZone(ZoneType.Battlefield).setCards(cards);
                        }
                        var hand=new ArrayList<Card>();
                        for(int i=0;i<k;i++)hand.add(fixture(p,false,2,2,""));
                        p.getZone(ZoneType.Hand).setCards(hand);
                        var deck=new ArrayList<Card>();
                        for(int i=0;i<k%6;i++)deck.add(fixture(p,true,0,0,""));
                        p.getZone(ZoneType.Library).setCards(deck);
                        for(int life:new int[]{3,5,7,12,20})for(int foe:new int[]{2,11,20}){
                            for(int i=0;i<seats;i++)game.getPlayers().get(i).setLife(i==seat?life:i==(seat+seats-1)%seats?foe:17,null);
                            for(int seed:new int[]{7,4096,51}){
                                var result=new StringBuilder();
                                for(int i=0;i<logic.length;i++){
                                    int min=i==1?1:0;
                                    int max=i==3?10:i==4?13:i==5||i==6?life:i==7?4:100;
                                    var sa=forge.game.ability.AbilityFactory.getAbility("SP$ ChooseNumber | AILogic$ "+logic[i]+" | Min$ "+min+" | Max$ "+max+" | Cost$ 1 | SpellDescription$ Test",source);
                                    sa.setActivatingPlayer(p);
                                    MyRandom.setRandom(new Random(seed));
                                    int answer=p.getController().chooseNumber(sa,"",min,max);
                                    result.append(" ").append(answer);
                                }
                                out.printf("%d %d %d %d %d %d%s%n",seats,seat,k,life,foe,seed,result.toString());
                            }
                        }
                    }
                }
            }
        }
    }
}
