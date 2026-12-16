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

public class SurveyReference extends ControlReference {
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

            profile="Default";
            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Dig"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var steps=List.of(PhaseType.UPKEEP,PhaseType.DRAW,PhaseType.MAIN1,PhaseType.COMBAT_BEGIN,
                PhaseType.COMBAT_DECLARE_BLOCKERS,PhaseType.MAIN2,PhaseType.END_OF_TURN);
            for(int k=0;k<6;k++){
                int depth=k<2?5:4;
                var source=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                    "Name:Probe","ManaCost:1","Types:"+(k%2==0?"Sorcery":"Instant"),
                    "A:SP$ DigMultiple | Cost$ 1 | DigNum$ "+depth+
                        " | ChangeValid$ Creature,"+(k<2?"Enchantment":"Land")+
                        (k<4?" | Reveal$ True | DestinationZone2$ Graveyard":"")+
                        " | Optional$ True | SpellDescription$ Probe.",
                    "Oracle:Probe.")),"TST",CardRarity.Common),p);
                var sa=source.getFirstSpellAbility();
                sa.setActivatingPlayer(p);
                for(int lib=0;lib<=9;lib++){
                    p.getZone(ZoneType.Library).setCards(SpellReference.probeCards(p,lib));
                    for(int hand:new int[]{1,2,5}){
                        var held=SpellReference.probeCards(p,hand-1);
                        held.add(source);
                        p.getZone(ZoneType.Hand).setCards(held);
                        for(int phase=0;phase<steps.size();phase++)for(int turn=0;turn<2;turn++){
                            if(k%2==0 && (turn!=0||phase!=2&&phase!=5))continue;
                            game.getPhaseHandler().devModeSet(steps.get(phase),turn==0?p:q,false,7);
                            sa.resetTargets();
                            MyRandom.setRandom(new Random(7));
                            boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                            out.printf("%d %d %d %d %d %d%n",k,lib,hand,phase,turn,play?1:0);
                        }
                    }
                }
                game.getPhaseHandler().devModeSet(PhaseType.END_OF_TURN,q,false,7);
                for(String group:List.of("1","23","42","5D","IA","2A","LL","L1","W5","4W","AE","1F","F3","04","B2","PP","12D","24I","D15","451","5AI","FI2","AWP","L2E","00A","1LD5","3215","W3LD")){
                    if(group.length()>depth)continue;
                    var cards=field(p,group);
                    p.getZone(ZoneType.Battlefield).setCards(List.of());
                    p.getZone(ZoneType.Library).setCards(cards);
                    MyRandom.setRandom(new Random(7));
                    String other=k<2?"Enchantment":"Land";
                    var valid=new HashMap<String,forge.game.card.CardCollection>();
                    valid.put("Creature",new forge.game.card.CardCollection());
                    valid.put(other,new forge.game.card.CardCollection());
                    for(var card:cards){
                        if(card.isCreature())valid.get("Creature").add(card);
                        if(k<2?card.isEnchantment():card.isLand())valid.get(other).add(card);
                    }
                    var picked=p.getController().chooseCardsForEffectMultiple(valid,sa,"",true);
                    out.printf("%d %s %d %d%n",k,group,picked.isEmpty()?-1:cards.indexOf(picked.get(0)),
                        picked.size()<2?-1:cards.indexOf(picked.get(1)));
                }
            }
        }
    }
}

