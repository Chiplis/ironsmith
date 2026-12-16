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

public class ConsultReference extends Reference {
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

            for(int n=2;n<=4;n++)for(int count:new int[]{0,1,4,19,20,36})for(int units=0;units<=Math.min(4,count);units++)
            for(int status=0;status<4;status++){
                var entries=new ArrayList<forge.game.player.RegisteredPlayer>();
                for(int i=0;i<n;i++)entries.add(registered("Seat"+i));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Consult"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var library=new ArrayList<Card>();
                for(int i=0;i<count;i++)library.add(i<units?TrickReference.creature(p,3,""):LandReference.land(p,4));
                p.getZone(ZoneType.Library).setCards(library);
                var druid=TrickReference.creature(p,2,"");
                var field=new ArrayList<Card>();
                if((status&1)!=0)field.add(druid);
                p.getZone(ZoneType.Battlefield).setCards(field);
                druid.setSickness(false);
                var hunt=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of("Name:Hunt","ManaCost:1","Types:Sorcery",
                    "A:SP$ DigUntil | Valid$ Card.nonLand | RevealedDestination$ Hand | SpellDescription$ Reveal.",
                    "Oracle:Reveal.")),"TST",CardRarity.Common),p);
                var hand=new ArrayList<Card>();
                hand.add(hunt);
                if((status&2)!=0)hand.add(LandReference.land(p,4));
                p.getZone(ZoneType.Hand).setCards(hand);
                var find=hunt.getFirstSpellAbility();
                find.setActivatingPlayer(p);
                var dig=forge.game.ability.AbilityFactory.getAbility("AB$ DigUntil | Cost$ 0 | Valid$ Land.Basic | FoundDestination$ Hand | RevealedDestination$ Graveyard | AILogic$ DontMillSelf | SpellDescription$ Dig.",druid);
                dig.setActivatingPlayer(p);
                var oath=forge.game.ability.AbilityFactory.getAbility("DB$ DigUntil | Defined$ TriggeredPlayer | Valid$ Creature | FoundDestination$ Battlefield | RevealedDestination$ Graveyard | AILogic$ OathOfDruids | Optional$ True",druid);
                oath.setActivatingPlayer(p);
                for(int step=0;step<3;step++){
                    game.getPhaseHandler().devModeSet(step==2?PhaseType.END_OF_TURN:PhaseType.MAIN1,step==0?p:q,false,6);
                    boolean confirm=SpellApiToAi.Converter.get(oath).confirmAction(p,oath,null,"",Map.of());
                    MyRandom.setRandom(new Random(7));
                    var sa=field.isEmpty()?find:dig;
                    boolean cast=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    if(field.isEmpty()&&step>0)continue;
                    out.printf("%d %d %d %d %d %d %d %d%n",n,count,units,status,step,confirm?1:0,cast?1:0,MyRandom.getRandom().nextInt(100));
                }
            }
        }
    }
}
