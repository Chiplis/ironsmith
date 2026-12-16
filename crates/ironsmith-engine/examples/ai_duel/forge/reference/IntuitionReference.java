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

public class IntuitionReference extends Reference {
    static List<Card> cards(Player p, String pattern) {
        var list=new ArrayList<Card>();
        for(char c:pattern.toCharArray()) {
            if(c=='-')continue;
            if(Character.isDigit(c))list.add(CurveReference.card(p,c-'0'));
            else {
                String name=switch(c) {
                    case 'D' -> "Donate";
                    case 'I' -> "Illusions of Grandeur";
                    case 'R' -> "Reanimate";
                    case 'A' -> "Accumulated Knowledge";
                    default -> "Intuition";
                };
                int cost=c=='I'?4:c=='A'?2:c=='R'?1:3;
                var lines=new ArrayList<>(List.of("Name:"+name,"Types:"+(c=='I'?"Enchantment":"Sorcery"),"ManaCost:"+cost,"Oracle:Test."));
                // Nonpermanents require a spell ability for hasEnoughManaSourcesToCast.
                if(c!='I')lines.add("A:SP$ Draw | NumCards$ 1 | SpellDescription$ Draw.");
                var rules=CardRules.fromScript(lines);
                var card=Card.fromPaperCard(new PaperCard(rules,"TST",CardRarity.Common),p);
                if(c=='R')card.setSVar("IsReanimatorCard","true");
                list.add(card);
            }
        }
        return list;
    }
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Intuition"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var source=cards(p,"T").get(0);
                var sa=forge.game.ability.AbilityFactory.getAbility("SP$ ChangeZone | Origin$ Library | Destination$ Hand | ChangeNum$ 3 | ChangeType$ Card | Cost$ 2 U | SpellDescription$ Search.",source);
                sa.setActivatingPlayer(p);
                for(var library:List.of("123456","0555302144","1231230012","333300555512","666TTTT22","0001111166644","AA212A553","A1A22226","III222DDD","DDDD4444","IIII2222","RRR222256","3211","000","123TTT")){
                    var lib=cards(p,library);
                    p.getZone(ZoneType.Library).setCards(lib);
                    for(String hand:List.of("-","R","12","56","I","D")){
                        p.getZone(ZoneType.Hand).setCards(cards(p,hand));
                        for(int life:new int[]{20,19,21})for(int lands:new int[]{0,2,4,6}) {
                            q.setLife(life,null);
                            p.getZone(ZoneType.Battlefield).setCards(cards(p,"0".repeat(lands)+(life==21?"I":"")));
                            MyRandom.setRandom(new Random(7));
                            var answer=SpecialCardAi.Intuition.considerMultiple(p,sa);
                            var result=new StringBuilder();
                            for(Card card:answer) {
                                if(!result.isEmpty())result.append(',');
                                result.append(lib.indexOf(card));
                            }
                            out.printf("%s %s %s %d %d %s%n",name,library,hand,life,lands,result.isEmpty()?"-":result);
                        }
                    }
                }
            }
        }
    }
}
