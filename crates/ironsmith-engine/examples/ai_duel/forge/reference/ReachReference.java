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

public class ReachReference extends Reference {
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
            String[] skills={
                "A:AB$ DealDamage | Cost$ T | NumDmg$ 1 | ValidTgts$ Creature,Player | SpellDescription$ Damage.",
                "A:AB$ DealDamage | Cost$ 2 T | NumDmg$ 3 | ValidTgts$ Player | SpellDescription$ Damage.",
                "A:AB$ DealDamage | Cost$ T | NumDmg$ 4 | ValidTgts$ Creature | SpellDescription$ Damage.",
                "A:AB$ DealDamage | Cost$ 1 | NumDmg$ 2 | ValidTgts$ Opponent | SpellDescription$ Damage.",
                "T:Mode$ Attacks | ValidCard$ Card.Self | Execute$ Drain | TriggerDescription$ Attack."
            };
            for(int a=0;a<skills.length;a++)for(int b=-1;b<skills.length;b++)
            for(int state=0;state<3;state++)for(int open=0;open<=3;open++)for(int burn=0;burn<2;burn++){
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Reach"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                var field=new ArrayList<Card>();
                for(int i=0;i<open;i++)field.add(LandReference.land(p,4));
                for(int k:new int[]{a,b}){
                    if(k<0)continue;
                    var unit=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of("Name:Source"+field.size(),"ManaCost:2",
                        "Types:Creature","PT:2/2",skills[k],"SVar:Drain:DB$ LoseLife | Defined$ Opponent | LifeAmount$ 2","Oracle:Reach.")),"TST",CardRarity.Common),p);
                    field.add(unit);
                }
                p.getZone(ZoneType.Battlefield).setCards(field);
                for(int i=open;i<field.size();i++){
                    var unit=field.get(i);
                    unit.setSickness(i==open && state==1);
                    if(i==open && state==2)unit.setTapped(true);
                }
                if(burn==1)p.getZone(ZoneType.Hand).setCards(List.of(TempoReference.card(p,6)));
                MyRandom.setRandom(new Random(7));
                int damage=ComputerUtil.possibleNonCombatDamage(p,q);
                out.printf("%d %d %d %d %d %d %d%n",a,b,state,open,burn,damage,MyRandom.getRandom().nextInt(100));
            }
        }
    }
}
