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

public class SelectorReference extends Reference {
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
            for(String pattern:List.of("aa","cc","ll","aA","aaA","aaaa","AaAa","ccccc","aac","ccaa","cllca","aaLlcC","aaccll","acaaca","AaaCCc","cAccla","cacclc","lllaaal","ccaccaA","cCcCaaA")){
                for(int split=0;split<=pattern.length();split++){
                    var items=new ArrayList<Card>();
                    for(int i=0;i<pattern.length();i++){
                        char type=pattern.charAt(i);
                        var card=fixture(i<split?p:q,false,2,2,"");
                        card.setName(Character.isUpperCase(type)?"Distinct":"Probe");
                        card.setType(CardType.parse(switch(Character.toLowerCase(type)){
                            case 'a'->"Artifact";
                            case 'l'->"Land";
                            default->"Creature";
                        },false));
                        items.add(card);
                    }
                    p.getZone(ZoneType.Battlefield).setCards(items.subList(0,split));
                    q.getZone(ZoneType.Battlefield).setCards(items.subList(split,items.size()));
                    for(int max:new int[]{1,2,3}){
                        var sa=AbilityFactory.getAbility("SP$ Destroy | ValidTgts$ Permanent | TargetMin$ 1 | TargetMax$ "+max+" | Cost$ 1 | SpellDescription$ Test",source);
                        sa.setActivatingPlayer(p);
                        var selector=new PossibleTargetSelector(sa,sa,0);
                        var groups=new ArrayList<String>();
                        while(selector.selectNextTargets()){
                            var chosen=new StringBuilder();
                            for(var target:sa.getTargets())chosen.append(items.indexOf(target));
                            groups.add(chosen.toString());
                        }
                        out.printf("%s %d %d %s%n",pattern,split,max,String.join(",",groups));
                    }
                }
            }
        }
    }
}
