// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class RiotReference extends Reference {
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var entries=List.of(registered("A"),registered("B"),registered("C"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Threshold"));
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        var r=game.getPlayers().get(2);
        game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,5);
        var phases=new PhaseType[]{PhaseType.MAIN1,PhaseType.COMBAT_BEGIN,PhaseType.COMBAT_DECLARE_ATTACKERS,PhaseType.MAIN2,PhaseType.MAIN1};
        try(var out=new PrintWriter(args[1])){
            for(int power:new int[]{1,2,3,5,8})for(boolean haste:new boolean[]{false,true}){
                var card=SearchReference.creature(p,"Test",power,haste);
                var sa=card.getFirstSpellAbility();
                sa.setActivatingPlayer(p);
                p.getZone(ZoneType.Hand).setCards(List.of(card));
                for(int life:new int[]{1,2,3,4,8,20})for(int other:new int[]{2,5,20}){
                    q.setLife(life,null);
                    r.setLife(other,null);
                    for(int phase=0;phase<phases.length;phase++){
                        game.getPhaseHandler().devModeSet(phases[phase],phase==4?q:p,false,5);
                        out.printf("%d %b %d %d %d %b%n",power,haste,life,other,phase,SpecialAiLogic.preferHasteForRiot(sa,p));
                    }
                }
            }
        }
    }
}
