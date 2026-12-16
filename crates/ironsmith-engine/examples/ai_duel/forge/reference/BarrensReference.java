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

public class BarrensReference extends Reference {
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
            var cardRules=CardRules.fromScript(List.of("Name:Crawling Barrens","ManaCost:no cost","Types:Land",
                "A:AB$ Mana | Cost$ T | Produced$ C | SpellDescription$ Add {C}.",
                "A:AB$ PutCounter | Cost$ 4 | CounterType$ P1P1 | CounterNum$ 2 | SubAbility$ DBAnimate | AILogic$ CrawlingBarrens | SpellDescription$ Put two counters.",
                "SVar:DBAnimate:DB$ Animate | Defined$ Self | Power$ 0 | Toughness$ 0 | Types$ Creature,Elemental | Optional$ True | StackDescription$ Animate.",
                "Oracle:Test"));
            for(int phase=0;phase<8;phase++)for(int state=0;state<3;state++)
            for(int them=0;them<7;them++) for(int counters:new int[]{0,2,4})for(int life:new int[]{3,20}){
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Barrens"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                p.setLife(life,null);
                q.setLife(life,null);
                var step=switch(phase){
                    case 0 -> PhaseType.MAIN1;
                    case 1,4 -> PhaseType.COMBAT_BEGIN;
                    case 2 -> PhaseType.MAIN2;
                    case 5 -> PhaseType.COMBAT_DECLARE_ATTACKERS;
                    case 6 -> PhaseType.COMBAT_DECLARE_BLOCKERS;
                    default -> PhaseType.END_OF_TURN;
                };
                game.getPhaseHandler().devModeSet(step,phase<4?p:q,false,7);
                var unit=Card.fromPaperCard(new PaperCard(cardRules,"TST",CardRarity.Uncommon),p);
                var field=new ArrayList<Card>();
                field.add(unit);
                for(int i=0;i<4;i++)field.add(LandReference.land(p,4));
                p.getZone(ZoneType.Battlefield).setCards(field);
                unit.setSickness(state==1);
                unit.setTapped(state==2);
                unit.setCounters(forge.game.card.CounterEnumType.P1P1,counters);
                int n=new int[]{0,1,2,3,5,4,4}[them];
                var other=fixture(q,false,n,n,them==5?"Flying":them==6?"Deathtouch":"");
                other.setSickness(false);
                q.getZone(ZoneType.Battlefield).setCards(them==0?List.of():List.of(other));
                if(phase==5 || phase==6){
                    var combat=new Combat(q);
                    game.getPhaseHandler().setCombat(combat);
                    if(them!=0)combat.addAttacker(other,p);
                }
                var sa=unit.getSpellAbilities().stream().filter(a->a.hasParam("AILogic")).findFirst().get();
                sa.setActivatingPlayer(p);
                var set=AiCardMemory.MemorySet.HELD_MANA_SOURCES_FOR_MAIN2;
                MyRandom.setRandom(new Random(7));
                var choice=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                boolean held=AiCardMemory.isRememberedCard(p,unit,set);
                var sub=sa.getSubAbility();
                boolean animate=SpellApiToAi.Converter.get(sub).confirmAction(p,sub,null,"",null);
                out.printf("%d %d %d %d %d %d %d %d%n",phase,state,them,counters,life,choice.willingToPlay()?1:0,held?1:0,animate?1:0);
            }
        }
    }
}
