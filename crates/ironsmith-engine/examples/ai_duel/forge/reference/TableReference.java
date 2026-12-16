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

public class TableReference extends RoundReference {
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

            String[] decks={"0010A3400104025004501001000","0020134050041200521015031100",
                "0010B24050031200521015031100","001024300104025004501001000"};
            for(int seed:List.of(7,42,99))for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int setup=0;setup<3;setup++){
                    var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D"))
                        .subList(0,setup==0?3:4);
                    if(setup==2)for(int i=0;i<4;i++)entries.get(i).setTeamNumber(i/2);
                    out.printf("Table %s %d %d",mode,setup,seed);
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Table"));
                    var players=game.getPlayers();
                    int k=0;
                    for(var p:players){
                        var cards=new ArrayList<Card>();
                        out.print(" "+decks[k]);
                        for(char c:decks[k++].toCharArray())cards.add(makeCard(p,c));
                        p.getZone(ZoneType.Hand).setCards(cards.subList(0,7));
                        p.getZone(ZoneType.Library).setCards(cards.subList(7,cards.size()));
                    }
                    out.println();
                    game.AI_TIMEOUT=120;
                    game.setAge(GameStage.Play);
                    game.setStartingPlayer(players.get(0));
                    MyRandom.setRandom(new Random(seed));
                    var phases=game.getPhaseHandler();
                    phases.setupFirstTurn(players.get(0),null);
                    int turns=0;
                    for(int i=0;i<1200 && phases.getTurn()<=12 && !game.isGameOver();i++){
                        var phase=phases.getPhase();
                        int turn=phases.getTurn();
                        phases.mainLoopStep();
                        if(phase==PhaseType.MAIN2 && phases.getPhase()!=phase){
                            out.print(turn);
                            for(var p:players)out.print(" "+state(p));
                            out.println();
                            turns++;
                            out.flush();
                        }
                    }
                    if(turns!=12)throw new AssertionError("Expected 12 turns, got "+turns);
                }
            }
        }
    }
}
