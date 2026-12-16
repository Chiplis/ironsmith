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

public class EnergyReference extends Reference {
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
            for(int phase=0;phase<7;phase++)for(int us=0;us<5;us++)
            for(int them=0;them<7;them++)for(int health:new int[]{3,10,20}){
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Energy"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                boolean own=phase<4;
                var step=switch(phase){
                    case 0 -> PhaseType.COMBAT_BEGIN;
                    case 1 -> PhaseType.COMBAT_DECLARE_ATTACKERS;
                    case 2,3,4 -> PhaseType.COMBAT_DECLARE_BLOCKERS;
                    default -> PhaseType.MAIN1;
                };
                game.getPhaseHandler().devModeSet(step,own?p:q,false,7);
                if(health!=20)q.setLife(health,null);
                var unit=fixture(p,false,us==4?3:1,us==4?3:1,us==1?"Trample":us==2?"Indestructible":us==3?"Wither":"");
                int n=new int[]{0,1,2,3,5,4,4}[them];
                var other=fixture(q,false,n,n,them==5?"First strike":them==6?"Indestructible":"");
                unit.setSickness(false);
                other.setSickness(false);
                p.getZone(ZoneType.Battlefield).setCards(List.of(unit));
                q.getZone(ZoneType.Battlefield).setCards(them==0?List.of():List.of(other));
                var sa=forge.game.ability.AbilityFactory.getAbility("AB$ Pump | Cost$ 0 | Defined$ Self | NumAtt$ 1 | NumDef$ 1 | SpellDescription$ Pump",unit);
                sa.setActivatingPlayer(p);
                if(phase<5){
                    if(phase>=3 && them==0)continue;
                    var combat=new Combat(own?p:q);
                    game.getPhaseHandler().setCombat(combat);
                    var attacker=own?unit:other;
                    if(phase!=0)combat.addAttacker(attacker,own?q:p);
                    if(phase>=3){
                        combat.addBlocker(attacker,own?other:unit);
                        combat.setBlocked(attacker,true);
                    }
                } else {
                    var spell=fixture(q,false,0,0,"");
                    spell.setType(CardType.parse("Instant",false));
                    var burn=forge.game.ability.AbilityFactory.getAbility("SP$ DealDamage | ValidTgts$ Creature | NumDmg$ "+(phase==5?1:4)+" | Cost$ R | SpellDescription$ Test",spell);
                    burn.setActivatingPlayer(q);
                    burn.getTargets().add(unit);
                    game.getStack().add(burn);
                }
                for(int energy:new int[]{3,5,6,9}){
                    p.setCounters(forge.game.card.CounterEnumType.ENERGY,energy);
                    var set=AiCardMemory.MemorySet.MANDATORY_ATTACKERS;
                    ((PlayerControllerAi)p.getController()).getAi().getCardMemory().clearMemorySet(set);
                    MyRandom.setRandom(new Random(7));
                    boolean answer=SpecialCardAi.ElectrostaticPummeler.consider(p,sa).willingToPlay();
                    boolean attack=AiCardMemory.isRememberedCard(p,unit,set);
                    out.printf("%d %d %d %d %d %d %d%n",phase,us,them,health,energy,answer?1:0,attack?1:0);
                }
            }
        }
    }
}
