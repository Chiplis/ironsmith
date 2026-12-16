// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.*;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class VariableReference extends Reference {
    public static void main(String[] args) throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var forest=CardRules.fromScript(List.of("Name:Forest","ManaCost:no cost","Types:Basic Land Forest","Oracle:"));
        var land=new PaperCard(forest,"TST",CardRarity.Common);
        var damage=CardRules.fromScript(List.of("Name:Flame","ManaCost:X 1","Types:Sorcery",
            "A:SP$ DealDamage | Cost$ X 1 | ValidTgts$ Creature,Player | NumDmg$ X | SpellDescription$ Deal damage.",
            "SVar:X:Count$xPaid","Oracle:Flame deals X damage to any target."));
        try(var out=new PrintWriter(args[1])){
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Variable"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                for(int turn:new int[]{4,12}) for(int count:new int[]{2,3,4,6,7,9}){
                    var lands=new ArrayList<Card>();
                    for(int i=0;i<count;i++) lands.add(Card.fromPaperCard(land,p));
                    p.getZone(ZoneType.Battlefield).setCards(lands);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,turn);
                    for(int life:new int[]{3,20}) for(int size:new int[]{0,2,5}){
                        q.setLife(life,null);
                        var enemy=fixture(q,false,size,size,"");
                        enemy.setSickness(false);
                        q.getZone(ZoneType.Battlefield).setCards(size==0?List.of():List.of(enemy));
                        var card=Card.fromPaperCard(new PaperCard(damage,"TST",CardRarity.Common),p);
                        p.getZone(ZoneType.Hand).setCards(List.of(card));
                        var sa=card.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(7));
                        var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        String target=!result.willingToPlay()?"pass":sa.getTargets().getFirstTargetedPlayer()==q?"foe":
                            sa.getTargets().getFirstTargetedCard()==enemy?"creature":"other";
                        out.printf("%s %d %d %d %d %s %d%n",name,turn,count,life,size,target,result.willingToPlay()?sa.getXManaCostPaid():0);
                    }
                }
            }
        }
    }
}
