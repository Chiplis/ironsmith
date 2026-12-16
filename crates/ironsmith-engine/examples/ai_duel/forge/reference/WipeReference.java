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

public class WipeReference extends Reference {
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
                var game=new Game(entries,rules,new Match(rules,entries,"Wipe"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                for(String us:List.of("-","a","c","ac","b","cc","l"))
                for(String them:List.of("-","a","b","d","ab","bb","bc","ccc","cccc","ccd","cccl","cccll","llll","llllll")){
                    var mine=field(p,us);
                    var others=field(q,them);
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    q.getZone(ZoneType.Battlefield).setCards(others);
                    for(int phase=0;phase<3;phase++){
                        game.getPhaseHandler().devModeSet(phase==0?PhaseType.MAIN1:phase==1?PhaseType.MAIN2:PhaseType.END_OF_TURN,phase==2?q:p,false,7);
                        var source=fixture(p,false,0,0,"");
                        source.setType(CardType.parse(phase==2?"Instant":"Sorcery",false));
                        source.setName("Wave");
                        p.getZone(ZoneType.Hand).setCards(List.of(source));
                        var decisions=new StringBuilder();
                        for(String type:List.of("Creature","Artifact","Permanent.nonLand","Permanent")){
                            for(String to:List.of("Hand","Exile")){
                                var sa=forge.game.ability.AbilityFactory.getAbility("SP$ ChangeZoneAll | Origin$ Battlefield | Destination$ "+to+" | ChangeType$ "+type+" | Cost$ 3 | SpellDescription$ Return",source);
                                sa.setActivatingPlayer(p);
                                MyRandom.setRandom(new Random(7));
                                decisions.append(SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay()?'1':'0');
                            }
                        }
                        out.printf("%s %s %s %d %s%n",mode,us,them,phase,decisions);
                    }
                }
            }
        }
    }

    static List<Card> field(Player p,String pattern){
        var list=new ArrayList<Card>();
        if(!pattern.equals("-"))for(char c:pattern.toCharArray()){
            if(c=='l'){list.add(LandReference.land(p,4));continue;}
            var card=fixture(p,false,3,3,"");
            if(c!='c'){
                card.setType(CardType.parse("Artifact",false));
                card.setManaCost(forge.card.mana.ManaCost.get(c=='a'?1:c=='b'?3:5));
            }
            list.add(card);
        }
        return list;
    }
}
