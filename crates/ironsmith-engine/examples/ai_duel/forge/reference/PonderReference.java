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

public class PonderReference extends Reference {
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
                var q=game.getPlayers().get(1);
                for(int lands=0;lands<=9;lands++)for(int rock:List.of(0,2))for(int held:List.of(0,1,2)){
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
                        artifact.addSpellAbility(AbilityFactory.getAbility("AB$ Mana | Cost$ T | Produced$ C | Amount$ 2",artifact));
                        field.add(artifact);
                    }
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    var hand=new ArrayList<Card>();
                    for(int i=0;i<held;i++)hand.add(fixture(p,true,0,0,""));
                    p.getZone(ZoneType.Hand).setCards(hand);
                    for(var actor:List.of(p,q)){
                        if(actor!=p && held!=0)continue;
                        var source=fixture(actor,false,0,0,"");
                        source.setType(CardType.parse("Sorcery",false));
                        for(String pattern:List.of("181","8AB","B1A","A48","841","AAA","840","B48A810","00A81B")){
                            var choices=new CardCollection();
                            for(char symbol:pattern.toCharArray()){
                                var card=fixture(p,symbol>='A',0,0,"");
                                if(symbol=='B'){
                                    card.setName("Well");
                                    card.setType(CardType.parse("Land",false));
                                    card.addSpellAbility(AbilityFactory.getAbility("AB$ Mana | Cost$ T | Produced$ G",card));
                                }else if(symbol<'A'){
                                    card.setType(CardType.parse("Sorcery",false));
                                    card.setManaCost(forge.card.mana.ManaCost.get(symbol-'0'));
                                }
                                choices.add(card);
                            }
                            p.getZone(ZoneType.Library).setCards(choices);
                            var sa=AbilityFactory.getAbility("SP$ RearrangeTopOfLibrary | Cost$ 1 | ValidTgts$ Player | NumCards$ 3 | MayShuffle$ True",source);
                            sa.setActivatingPlayer(actor);
                            sa.getTargets().add(p);
                            var stack=actor.getController().orderMoveToZoneList(choices,ZoneType.Library,sa);
                            var ordered=new ArrayList<Card>();
                            for(var card:stack)ordered.add(0,card);
                            p.getZone(ZoneType.Library).setCards(ordered);
                            var sequence=new StringBuilder();
                            for(var card:ordered)sequence.append(choices.indexOf(card));
                            boolean shuffle=SpellApiToAi.Converter.get(sa).confirmAction(actor,sa,null,"",null);
                            out.printf("%s %d %d %d %d %s %s %d%n",mode,lands,rock,held,actor==p?0:1,pattern,sequence,shuffle?1:0);
                        }
                    }
                }
            }
        }
    }
}
