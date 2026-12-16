// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class ArmyReference extends Reference {
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Army"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                for(int life:new int[]{3,20}) for(int a:new int[]{1,3,5}) for(int b:new int[]{1,2,4})
                    for(int size:new int[]{1,2,3,4,6}) for(int mode=0;mode<2;mode++){
                        p.setLife(20,null);
                        q.setLife(life,null);
                        var first=fixture(p,false,a,a,"");
                        var second=fixture(p,false,b,b,mode==1?"Flying":"");
                        var guard=fixture(q,false,size,size,"");
                        first.setName("First");
                        second.setName("Second");
                        guard.setName("Guard");
                        p.getZone(ZoneType.Battlefield).setCards(List.of(first,second));
                        q.getZone(ZoneType.Battlefield).setCards(List.of(guard));
                        first.setSickness(false);
                        second.setSickness(false);
                        guard.setSickness(false);
                        game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,5);
                        var combat=new Combat(p);
                        game.getPhaseHandler().setCombat(combat);
                        MyRandom.setRandom(new Random(7));
                        p.getController().declareAttackers(p,combat);
                        int attack=(combat.isAttacking(first)?1:0)+(combat.isAttacking(second)?2:0);
                        game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_BLOCKERS,p,false,5);
                        combat=new Combat(p);
                        game.getPhaseHandler().setCombat(combat);
                        combat.addAttacker(first,q);
                        combat.addAttacker(second,q);
                        MyRandom.setRandom(new Random(7));
                        q.getController().declareBlockers(q,combat);
                        int block=(!combat.getBlockers(first).isEmpty()?1:0)+(!combat.getBlockers(second).isEmpty()?2:0);
                        out.printf("%s %d %d %d %d %d %d %d%n",name,life,a,b,size,mode,attack,block);
                    }
            }
        }
    }
}
