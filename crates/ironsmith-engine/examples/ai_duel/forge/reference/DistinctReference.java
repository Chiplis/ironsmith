// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.ai.simulation.*;
import forge.ai.simulation.GameStateEvaluator.Score;
import forge.game.ability.AbilityFactory;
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

public class DistinctReference extends Reference {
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

            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Modes"));
            var p=game.getPlayers().get(0);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
            var source=fixture(p,false,0,0,"");
            source.setType(CardType.parse("Sorcery",false));
            p.getZone(ZoneType.Hand).setCards(List.of(source));
            for(String first:List.of("AB","ABC","AAC","CAC","ACCA","DADB","ABACAD","AAAAAAAA","DCABACBD"))
            for(String second:List.of("AB","BA","CBB","BBCD","DAADC","CABBA")){
                var a=new forge.game.card.CardCollection();
                var b=new forge.game.card.CardCollection();
                for(int i=0;i<2;i++){
                    String pattern=i==0?first:second;
                    for(char ch:pattern.toCharArray()){
                        var c=fixture(p,false,2,2,"");
                        c.setName(Character.toString(ch));
                        (i==0?a:b).add(c);
                    }
                }
                var controller=new SimulationController(new Score(0));
                var picker=new SpellAbilityChoicesIterator(controller);
                var pairs=new ArrayList<String>();
                do{
                    var card=picker.chooseCard(a);
                    var next=picker.chooseCard(b);
                    pairs.add(""+a.indexOf(card)+b.indexOf(next));
                }while(picker.advance(new Score(0)));
                out.printf("%s %s %s%n",first,second,String.join(",",pairs));
            }
        }
    }
}
