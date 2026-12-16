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

public class LegendReference extends Reference {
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

            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Legend"));
                var p=game.getPlayers().get(0);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
                var sa=new forge.game.spellability.SpellAbility.EmptySa(
                    forge.game.ability.ApiType.InternalLegendaryRule,new Card(-1,game),p);
                for(String stats:List.of("12","21","11","23","432","234","222","121","311","122","000")){
                    boolean ice=stats.charAt(0)=='0';
                    var counters=ice?forge.game.card.CounterEnumType.ICE:forge.game.card.CounterEnumType.KI;
                    var legends=new ArrayList<Card>();
                    for(char ch:stats.toCharArray()){
                        var lines=new ArrayList<String>();
                        if(ice)lines.addAll(List.of("Name:Dark Depths","ManaCost:no cost","Types:Legendary Snow Land","Oracle:Probe."));
                        else lines.addAll(List.of("Name:Probe","ManaCost:1","Types:Legendary Creature","PT:"+ch+"/"+ch,"Oracle:Probe."));
                        legends.add(Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p));
                    }
                    p.getZone(ZoneType.Battlefield).setCards(legends);
                    for(int a=0;a<=2;a++)for(int b=0;b<=2;b++)for(int c=0;c<=(stats.length()==2?0:2);c++){
                        int[] values={a,b,c};
                        for(int i=0;i<legends.size();i++)legends.get(i).setCounters(counters,values[i]);
                        MyRandom.setRandom(new Random(7));
                        var keep=new forge.ai.ability.LegendaryRuleAi().chooseSingleCard(p,sa,legends,false,p,Map.of());
                        out.printf("%s %s %d %d %d %d%n",mode,stats,a,b,c,legends.indexOf(keep));
                    }
                }
            }
        }
    }
}
