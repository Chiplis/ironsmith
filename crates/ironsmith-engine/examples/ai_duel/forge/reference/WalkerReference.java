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

public class WalkerReference extends Reference {
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Walker"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var walker=ProliferateReference.entity(q,2);
                for(String pattern:List.of("1","2","4","T","42","24","43","33"))
                for(String unit:List.of("01","11","12","22","23","33","44"))
                for(int token:new int[]{0,1})for(int loyalty:new int[]{1,4,7})for(int seed:new int[]{7,12}){
                    var army=new ArrayList<Card>();
                    for(char ch:pattern.toCharArray()){
                        int size=ch=='T'?4:ch-'0';
                        var c=fixture(p,false,size,size,ch=='T'?"Trample":"");
                        c.setSickness(false);
                        army.add(c);
                    }
                    var guard=fixture(q,false,unit.charAt(0)-'0',unit.charAt(1)-'0',"");
                    guard.setManaCost(forge.card.mana.ManaCost.get(0));
                    if(token==1)guard.setGamePieceType(GamePieceType.TOKEN);
                    guard.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(army);
                    q.getZone(ZoneType.Battlefield).setCards(List.of(guard,walker));
                    walker.setCounters(forge.game.card.CounterEnumType.LOYALTY,loyalty);
                    game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_BLOCKERS,p,false,5);
                    var combat=new Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    for(var a:army)combat.addAttacker(a,walker);
                    MyRandom.setRandom(new Random(seed));
                    q.getController().declareBlockers(q,combat);
                    int block=-1;
                    for(int j=0;j<army.size();j++)if(!combat.getBlockers(army.get(j)).isEmpty())block=j;
                    out.printf("%s %s %s %d %d %d %d%n",name,pattern,unit,token,loyalty,seed,block);
                }
            }
        }
    }
}
