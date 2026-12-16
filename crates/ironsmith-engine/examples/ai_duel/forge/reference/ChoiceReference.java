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

public class ChoiceReference extends Reference {
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"X"));
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        var effect=CardRules.fromScript(List.of("Name:Choice","ManaCost:X 1","Types:Sorcery",
            "A:SP$ Draw | Cost$ X 1 | NumCards$ 1 | SpellDescription$ Draw.",
            "SVar:X:Count$xPaid","Oracle:Draw a card."));
        game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
        try(var out=new PrintWriter(args[1])){
            for(int mana=1;mana<=7;mana++){
                var field=new ArrayList<Card>();
                for(int i=0;i<mana;i++)field.add(LandReference.land(p,4));
                p.getZone(ZoneType.Battlefield).setCards(field);
                for(int n:new int[]{0,2,3,20}) for(int a:new int[]{0,1,2,3,4,6}) for(int b:new int[]{0,1,5}){
                    var enemies=new ArrayList<Card>();
                    for(int size:new int[]{a,b}) if(size>0)enemies.add(fixture(q,false,size,size,""));
                    q.getZone(ZoneType.Battlefield).setCards(enemies);
                    p.getZone(ZoneType.Library).setCards(StrategyReference.creatures(p,n));
                    var card=Card.fromPaperCard(new PaperCard(effect,"TST",CardRarity.Common),p);
                    p.getZone(ZoneType.Hand).setCards(List.of(card));
                    var sa=card.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(7));
                    boolean play=SpecialCardAi.MultipleChoice.consider(p,sa);
                    out.printf("%d %d %d %d %d%n",mana,n,a,b,play?sa.getXManaCostPaid():0);
                }
            }
        }
    }
}
