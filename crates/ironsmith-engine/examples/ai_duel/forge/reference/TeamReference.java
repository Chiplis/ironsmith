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

public class TeamReference extends Reference {
    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var damage=CardRules.fromScript(List.of("Name:Flame","ManaCost:1","Types:Sorcery",
            "A:SP$ DealDamage | Cost$ 1 | ValidTgts$ Creature,Player | NumDmg$ 3 | SpellDescription$ Deal damage.",
            "Oracle:Flame deals 3 damage to any target."));
        try(var out=new PrintWriter(args[1])){
            for(int team:new int[]{0,1}) {
                var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D"));
                if(team==1) for(int i=0;i<4;i++) entries.get(i).setTeamNumber(i/2);
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Team"));
                var players=game.getPlayers();
                for(int i=0;i<4;i++){
                    var p=players.get(i);
                    var card=Card.fromPaperCard(new PaperCard(damage,"TST",CardRarity.Common),p);
                    p.getZone(ZoneType.Hand).setCards(List.of(card));
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
                    for(int a:new int[]{1,3,20}) for(int b:new int[]{2,5,20}) for(int c:new int[]{2,3,7,8,20}){
                        int[] life={20,a,b,c};
                        for(int j=0;j<4;j++) players.get((i+j)%4).setLife(life[j],null);
                        var sa=card.getFirstSpellAbility();
                        sa.resetTargets();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(7));
                        var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        int recipient=!result.willingToPlay()?-1:players.indexOf(sa.getTargets().getFirstTargetedPlayer());
                        out.printf("%d %d %d %d %d %d%n",team,i,a,b,c,recipient);
                    }
                    p.getZone(ZoneType.Hand).setCards(List.of());
                }
            }
        }
    }
}
