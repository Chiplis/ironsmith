// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.ability.AbilityFactory;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class BacklashReference extends Reference {
    static ArrayList<Card> group(Player p,String s) {
        var cards=new ArrayList<Card>();
        for(char c:s.toCharArray()){
            if(c=='-')continue;
            int power=Character.isDigit(c)?c-'0':switch(c){case 'D' -> 0;case 'T' -> 2;case 'I' -> 5;default -> 3;};
            var card=fixture(p,false,power,c=='T'?5:c=='D'?1:power,c=='I'||c=='D'?"Indestructible":"");
            card.setName(switch(c){case 'D'->"Stuffy Doll";case 'R'->"Boros Reckoner";case 'S'->"Spitemare";default->"Unit";});
            cards.add(card);
        }
        return cards;
    }
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            var players=List.of(registered("A"),registered("B"),registered("C"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(players,rules,new Match(rules,players,"Backlash"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var r=game.getPlayers().get(2);
            var source=fixture(p,false,0,0,"");
            source.setType(forge.card.CardType.parse("Sorcery",false));
            p.getZone(ZoneType.Hand).setCards(List.of(source));
            var sa=AbilityFactory.getAbility("SP$ Branch | Cost$ B | ValidTgts$ Creature,Planeswalker | AILogic$ GrislySigil | SpellDescription$ Damage",source);
            sa.setActivatingPlayer(p);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
            for(String own:List.of("-","1","36","D","R4","S","2SR","6DR","IRD","I","T"))for(String one:List.of("-","T","I","2","16","I1T","5T","12","SI","4R","D"))for(String two:List.of("-","T","5","23","6I")){
                var mine=group(p,own);
                var first=group(q,one);
                var second=group(r,two);
                p.getZone(ZoneType.Battlefield).setCards(mine);
                q.getZone(ZoneType.Battlefield).setCards(first);
                r.getZone(ZoneType.Battlefield).setCards(second);
                var menu=new ArrayList<>(mine);
                menu.addAll(first);
                menu.addAll(second);
                MyRandom.setRandom(new Random(7));
                var aura=SpecialCardAi.GuiltyConscience.getBestAttachTarget(p,sa,menu);
                sa.resetTargets();
                boolean cast=SpecialCardAi.GrislySigil.consider(p,sa);
                out.printf("%s %s %s %d %d%n",own,one,two,menu.indexOf(aura),
                    cast?menu.indexOf(sa.getTargets().getFirstTargetedCard()):-1);
            }
        }
    }
}
