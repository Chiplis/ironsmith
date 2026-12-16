// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.ability.AbilityFactory;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class ArrangeReference extends Reference {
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
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Scry"));
                var p=game.getPlayers().get(0);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
                var choices=new CardCollection();
                for(int i=0;i<10;i++){
                    var c=fixture(p,i<3, i>=6?2:1, i>=6?2:1, i==7?"Flying":"");
                    if(i==1){
                        c.setType(CardType.parse("Land",false));
                        c.setName("Maze");
                    }
                    if(i==2){
                        c.setType(CardType.parse("Land",false));
                        c.setName("Well");
                    }
                    if(i==3){
                        c.setType(CardType.parse("Artifact",false));
                        c.setName("Mox Emerald");
                        c.setManaCost(forge.card.mana.ManaCost.get(0));
                    }
                    if(i>=2&&i<=3)c.addSpellAbility(AbilityFactory.getAbility("AB$ Mana | Cost$ T | Produced$ G",c));
                    if(i>=4)c.setManaCost(forge.card.mana.ManaCost.get(new int[]{1,2,3,2,5,8}[i-4]));
                    if(i==9)c.setType(CardType.parse("Sorcery",false));
                    choices.add(c);
                }
                for(int lands=0;lands<=8;lands++)for(int rock:List.of(0,2))for(int army:List.of(0,3,4,5))
                for(int held=0;held<=2;held++)for(int extra:List.of(-1,0,1)){
                    var field=new ArrayList<Card>();
                    for(int i=0;i<lands;i++){
                        var land=fixture(p,true,0,0,"");
                        land.addSpellAbility(AbilityFactory.getAbility("AB$ Mana | Cost$ T | Produced$ G",land));
                        if(i%2==0)land.setTapped(true);
                        field.add(land);
                    }
                    if(rock>0){
                        var artifact=fixture(p,false,0,0,"");
                        artifact.setType(CardType.parse("Artifact",false));
                        artifact.addSpellAbility(AbilityFactory.getAbility("AB$ Mana | Cost$ T | Produced$ C | Amount$ "+rock,artifact));
                        field.add(artifact);
                    }
                    for(int i=0;i<army;i++){
                        var body=fixture(p,false,2,2,"");
                        body.setManaCost(forge.card.mana.ManaCost.get(i==0?4:2));
                        field.add(body);
                    }
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    var hand=new ArrayList<Card>();
                    for(int i=0;i<held;i++)hand.add(fixture(p,true,0,0,""));
                    p.getZone(ZoneType.Hand).setCards(hand);
                    var library=new ArrayList<Card>(choices);
                    if(extra!=0)for(int i=0;i<12;i++)library.add(fixture(p,false,extra<0?0:6,extra<0?1:6,""));
                    p.getZone(ZoneType.Library).setCards(library);
                    for(int method=0;method<2;method++){
                        MyRandom.setRandom(new Random(lands+army+held));
                        var split=method==0?p.getController().arrangeForScry(choices):p.getController().arrangeForSurveil(choices);
                        var top=new StringBuilder("-");
                        var away=new StringBuilder("-");
                        for(var c:split.getLeft())top.append(choices.indexOf(c));
                        for(var c:split.getRight())away.append(choices.indexOf(c));
                        out.printf("%s %d %d %d %d %d %d %s %s%n",mode,lands,rock,army,held,extra,method,top,away);
                    }
                }
            }
        }
    }
}
