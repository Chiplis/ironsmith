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

public class BulwarkReference extends Reference {
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Bulwark"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                for(int life:new int[]{5,20})for(int power:new int[]{1,3,5})for(int toughness:new int[]{2,5})
                for(int size:new int[]{0,1,2,4,6})for(int mode=0;mode<6;mode++)for(int seed:new int[]{7,93}){
                    p.setLife(20,null);
                    q.setLife(life,null);
                    var lead=fixture(p,false,power,toughness,"");
                    var guard=fixture(q,false,size,5,"");
                    var allies=new ArrayList<Card>();
                    allies.add(lead);
                    if(mode>=4)allies.add(fixture(p,false,2,2,"Flying"));
                    var defenders=new ArrayList<Card>();
                    defenders.add(guard);
                    if(mode!=0)defenders.add(fixture(q,false,1,1,mode==2||mode==4?"Lifelink":mode==3||mode==5?"Wither":""));
                    p.getZone(ZoneType.Battlefield).setCards(allies);
                    q.getZone(ZoneType.Battlefield).setCards(defenders);
                    for(var card:allies)card.setSickness(false);
                    for(var card:defenders)card.setSickness(false);
                    game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,5);
                    var combat=new Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    MyRandom.setRandom(new Random(seed));
                    p.getController().declareAttackers(p,combat);
                    int attack=(combat.isAttacking(lead)?1:0)+(mode>=4&&combat.isAttacking(allies.get(1))?2:0);
                    out.printf("%s %d %d %d %d %d %d %d %d%n",name,life,power,toughness,size,mode,seed,attack,MyRandom.getRandom().nextInt(100));
                }
            }
        }
    }
}
