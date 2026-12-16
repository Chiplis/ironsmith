// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.ai.simulation.*;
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

public class DivideReference extends Reference {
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
            var game=new Game(entries,rules,new Match(rules,entries,"Target"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
            var source=fixture(p,false,0,0,"");
            source.setType(CardType.parse("Sorcery",false));
            p.getZone(ZoneType.Hand).setCards(List.of(source));
            var items=new ArrayList<Card>();
            for(int i=0;i<8;i++)items.add(fixture(p,false,i+1,2,""));
            p.getZone(ZoneType.Battlefield).setCards(items);
            for(int total=1;total<=13;total++){
                for(int limit=1;limit<=Math.min(6,total);limit++){
                    var sa=AbilityFactory.getAbility("SP$ PutCounter | ValidTgts$ Creature.YouCtrl | TargetMin$ 1 | TargetMax$ "+limit+" | Cost$ 1 | CounterType$ P1P1 | CounterNum$ "+total+" | DividedAsYouChoose$ "+total+" | SpellDescription$ Distribute",source);
                    sa.setActivatingPlayer(p);
                    var selector=new PossibleTargetSelector(sa,sa,0);
                    while(selector.selectNextTargets()){
                        var line=new StringBuilder();
                        for(var t:sa.getTargets())line.append(" ").append(items.indexOf(t)).append(" ").append(sa.getDividedValue(t));
                        out.printf("%d %d%s%n",total,limit,line);
                    }
                }
            }
        }
    }
}
