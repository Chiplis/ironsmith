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

public class WeightedReference extends Reference {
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
            for(int n=2;n<=4;n++){
                var names=new ArrayList<String>();
                for(int i=0;i<n;i++){
                    source.setSVar("DB"+i,"DB$ GainLife | Pawprint$ "+(i+1)+" | LifeAmount$ "+(i+1)+" | Defined$ You | SpellDescription$ Gain life.");
                    names.add("DB"+i);
                }
                for(int max=1;max<=(n==2 ? 9:6);max++)for(int min=0;min<=Math.min(2,max);min++){
                    boolean repeat=true;
                    var sa=AbilityFactory.getAbility("SP$ Charm | Choices$ "+String.join(",",names)+" | CanRepeatModes$ True | Pawprint$ "+max+" | CharmNum$ "+max+" | MinCharmNum$ "+min+" | Cost$ 1 | SpellDescription$ Choose",source);
                    sa.setActivatingPlayer(p);
                    var subs=sa.getAdditionalAbilityList("Choices");
                    for(var sub:subs)sub.setActivatingPlayer(p);
                    var sim=new SimulationController(new Score(0));
                    var picker=new SpellAbilityChoicesIterator(sim);
                    var order=new ArrayList<String>();
                    do{
                        var modes=picker.chooseModesForAbility(sa,subs,min,max,repeat);
                        var selected=new StringBuilder();
                        for(var mode:modes)selected.append(subs.indexOf(mode));
                        // Only project choices payable with the actual point budget.
                        int spent=modes.stream().mapToInt(m -> Integer.parseInt(m.getParam("Pawprint"))).sum();
                        if(spent>=min && spent<=max)order.add(selected.toString());
                    }while(picker.advance(new Score(0)));
                    out.printf("%d %d %d %d %s%n",n,min,max,repeat?1:0,String.join(",",order));
                }
            }
        }
    }
}
