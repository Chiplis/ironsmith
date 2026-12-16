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

public class ProductReference extends Reference {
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
            for(int n:new int[]{2,3,5,9,12}){
                var items=new ArrayList<Card>();
                for(int i=0;i<n;i++)items.add(fixture(q,false,i+1,2,""));
                q.getZone(ZoneType.Battlefield).setCards(items);
                for(int a:new int[]{1,2})for(int b:new int[]{1,3})for(int count=2;count<=3;count++){
                    var plans=new ArrayList<forge.game.spellability.SpellAbility>();
                    for(int i=0;i<count;i++){
                        var sa=AbilityFactory.getAbility((i==0?"SP":"DB")+"$ Destroy | ValidTgts$ Creature | TargetMin$ 1 | TargetMax$ "+(i==0?a:i==1?b:1)+" | SpellDescription$ Test"+(i==0?" | Cost$ 1":""),source);
                        sa.setActivatingPlayer(p);
                        if(i!=0)plans.get(i-1).setSubAbility((forge.game.spellability.AbilitySub)sa);
                        plans.add(sa);
                    }
                    var selector=new MultiTargetSelector(plans.get(0),null);
                    int total=0;
                    long hash=7;
                    while(selector.selectNextTargets()){
                        total++;
                        for(var plan:plans){
                            for(var target:plan.getTargets())hash=31*hash+items.indexOf(target);
                        }
                        hash=31*hash-1;
                    }
                    out.printf("%d %d %d %d %d %d%n",n,a,b,count,total,hash);
                }
            }
        }
    }
}
