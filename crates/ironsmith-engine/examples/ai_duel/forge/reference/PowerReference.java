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

public class PowerReference extends Reference {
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
        var effect=CardRules.fromScript(List.of("Name:Threshold","ManaCost:4 W","Types:Sorcery",
            "A:SP$ DestroyAll | Cost$ 4 W | ValidTgts$ Creature | ValidCards$ Creature | SpellDescription$ Destroy larger creatures.",
            "Oracle:Destroy all creatures with power greater than target creature's power."));
        var card=Card.fromPaperCard(new PaperCard(effect,"TST",CardRarity.Common),p);
        var sa=card.getFirstSpellAbility();
        sa.setActivatingPlayer(p);
        p.getZone(ZoneType.Hand).setCards(List.of(card));
        try(var out=new PrintWriter(args[1])){
            for(int a:new int[]{0,1,2,4,6})for(int b:new int[]{0,1,2,5}){
                var own=new ArrayList<Card>();
                if(a>0)own.add(SearchReference.creature(p,"First",a,false));
                if(b>0)own.add(SearchReference.creature(p,"Second",b,false));
                p.getZone(ZoneType.Battlefield).setCards(own);
                for(int c:new int[]{0,1,2,3,4,5,6})for(int d:new int[]{0,2,3,6}){
                    q.getZone(ZoneType.Battlefield).setCards(c==0?List.of():List.of(SearchReference.creature(q,"Other",c,false)));
                    r.getZone(ZoneType.Battlefield).setCards(d==0?List.of():List.of(SearchReference.creature(r,"Last",d,false)));
                    sa.resetTargets();
                    boolean play=SpecialCardAi.FellTheMighty.consider(p,sa).decision()==AiPlayDecision.WillPlay;
                    out.printf("%d %d %d %d %s%n",a,b,c,d,play?sa.getTargets().getTargetCards().getFirst().getName():"pass");
                }
            }
        }
    }
}
