// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.ability.AbilityFactory;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class SacrificeReference extends Reference {
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Sacrifice"));
        var p=game.getPlayers().get(0);
        game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,5);
        var random=new Random(19);
        try(var out=new PrintWriter(args[1])){
            for(int i=0;i<100;i++){
                var all=new ArrayList<Card>();
                var source=fixture(p,false,12,12,"");
                source.setName("Beast");
                all.add(source);
                var copy=fixture(p,false,12,12,"");
                copy.setName("Beast");
                all.add(copy);
                var trigger=AbilityFactory.getAbility("AB$ Sacrifice | Cost$ 0 | SpellDescription$ Test",source);
                for(int j=0;j<7;j++){
                    int power=j==0?0:j==1?12:random.nextInt(9);
                    int toughness=1+random.nextInt(9);
                    var unit=fixture(p,false,power,toughness,"");
                    unit.setName("Unit"+j);
                    all.add(unit);
                    out.printf("%d %d ",power,toughness);
                }
                p.getZone(ZoneType.Battlefield).setCards(all);
                var revised=SpecialCardAi.PhyrexianDreadnought.reviseCreatureSacList(p,trigger,new CardCollection(all));
                out.print("=");
                for(var c:revised)out.print(" "+all.indexOf(c));
                out.println();
            }
        }
    }
}
