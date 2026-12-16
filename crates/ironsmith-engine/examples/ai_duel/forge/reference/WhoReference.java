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
import forge.game.ability.AbilityFactory;

public class WhoReference extends Reference {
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

            var rand=new Random(2003);
            for(int n=2;n<=6;n++)for(int teams=0;teams<=(n==4?1:0);teams++){
                var seats=new ArrayList<forge.game.player.RegisteredPlayer>();
                for(int i=0;i<n;i++)seats.add(registered("P"+i));
                if(teams==1)for(int i=0;i<4;i++)seats.get(i).setTeamNumber(i/2);
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(seats,rules,new Match(rules,seats,"Choice"));
                var players=game.getPlayers();
                for(int i=0;i<n;i++){
                    var p=players.get(i);
                    for(int trial=0;trial<64;trial++){
                        out.printf("%d %d %d",n,teams,i);
                        var choices=new ArrayList<Player>();
                        for(var q:players){
                            int life=2+rand.nextInt(19);
                            int hand=rand.nextInt(8),deck=rand.nextInt(10),army=rand.nextInt(6),lands=rand.nextInt(5);
                            q.setLife(life,null);
                            q.getZone(ZoneType.Hand).setCards(SpellReference.cards(q,hand));
                            q.getZone(ZoneType.Library).setCards(SpellReference.cards(q,deck));
                            var cards=SpellReference.cards(q,army);
                            for(int k=0;k<lands;k++)cards.add(fixture(q,true,0,0,""));
                            q.getZone(ZoneType.Battlefield).setCards(cards);
                            out.printf(" %d,%d,%d,%d,%d",life,hand,deck,army,lands);
                            if(rand.nextInt(4)!=0)choices.add(q);
                        }
                        if(choices.isEmpty())choices.add(p);
                        Collections.shuffle(choices,rand);
                        out.print(" ");
                        for(var q:choices)out.print(players.indexOf(q));
                        for(var logic:List.of("","Protect","Curse","Pump","BestAllyBoardPosition","MostCardsInHand","LeastCreatures")){
                            var sa=AbilityFactory.getAbility("SP$ ChoosePlayer | Defined$ You | Choices$ Player | Cost$ 1"+
                                (logic.isEmpty()?"":logic.equals("Protect")?" | Protect$ True":" | AILogic$ "+logic),fixture(p,false,0,0,""));
                            sa.setActivatingPlayer(p);
                            var answer=((forge.ai.ability.ChoosePlayerAi)SpellApiToAi.Converter.get(sa)).chooseSinglePlayer(p,sa,choices,new HashMap<>());
                            out.print(" "+choices.indexOf(answer));
                        }
                        out.println();
                    }
                }
            }
        }
    }
}
