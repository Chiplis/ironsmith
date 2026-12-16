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

public class SiegeReference extends Reference {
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

            for(String name:List.of("Default","Reckless")){
                profile=name;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Siege"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,5);
                var high=ProliferateReference.entity(q,2);
                high.setManaCost(forge.card.mana.ManaCost.get(5));
                var low=ProliferateReference.entity(q,2);
                var ultimate=ProliferateReference.entity(q,2);
                var ability=forge.game.ability.AbilityFactory.getAbility("AB$ Draw | Cost$ SubCounter<6/LOYALTY> | Planeswalker$ True | Ultimate$ True | NumCards$ 5 | SpellDescription$ Draw five cards.",ultimate);
                ultimate.addSpellAbility(ability);
                for(String army:List.of("14","31","321","1124","1243","35","2F4","4F1"))
                for(int a:new int[]{1,3,7})for(int b:new int[]{0,2,6})for(int special:new int[]{0,1})
                for(int blocks=0;blocks<2;blocks++)for(int life:new int[]{4,20}){
                    var attackers=new ArrayList<Card>();
                    for(char ch:army.toCharArray()){
                        int size=ch=='F'?2:ch-'0';
                        var c=fixture(p,false,size,size,ch=='F'?"Flying":"");
                        c.setSickness(false);
                        attackers.add(c);
                    }
                    var walker=special==0?low:ultimate;
                    var defenders=new ArrayList<Card>();
                    defenders.add(walker);
                    if(b>0)defenders.add(high);
                    if(blocks==1)defenders.add(fixture(q,false,0,1,""));
                    p.getZone(ZoneType.Battlefield).setCards(attackers);
                    q.getZone(ZoneType.Battlefield).setCards(defenders);
                    walker.setCounters(forge.game.card.CounterEnumType.LOYALTY,a);
                    high.setCounters(forge.game.card.CounterEnumType.LOYALTY,b);
                    q.setLife(life,null);
                    MyRandom.setRandom(new Random(7));
                    var combat=new Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    p.getController().declareAttackers(p,combat);
                    var result=new StringBuilder();
                    for(var unit:attackers){
                        var defender=combat.getDefenderByAttacker(unit);
                        result.append(defender==q?'p':defender==walker?'a':defender==high?'b':'-');
                    }
                    out.printf("%s %s %d %d %d %d %d %s%n",name,army,a,b,special,blocks,life,result);
                }
            }
        }
    }
}
