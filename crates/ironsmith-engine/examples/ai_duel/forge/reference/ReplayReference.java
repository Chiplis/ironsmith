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

public class ReplayReference extends Reference {
    static PaperCard draw(String name,int cost) {
        var rules=CardRules.fromScript(List.of("Name:"+name,"ManaCost:"+cost,"Types:Sorcery",
            "A:SP$ Draw | Cost$ "+cost+" | NumCards$ 1 | SpellDescription$ Draw a card.",
            "Oracle:Draw a card."));
        return new PaperCard(rules,"TST",CardRarity.Common);
    }
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Replay"));
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        var source=Card.fromPaperCard(draw("Permission",3),p);
        var sa=source.getFirstSpellAbility();
        sa.setActivatingPlayer(p);
        p.getZone(ZoneType.Hand).setCards(List.of(source));
        p.getZone(ZoneType.Library).setCards(StrategyReference.creatures(p,15));
        var cantrip=draw("Vision",1);
        try(var out=new PrintWriter(args[1])){
            // Plain cards are filtered by Card.getAllPossibleAbilities before
            // the handler copies the spell. Also model cards already
            // playable from the graveyard to exercise the inner checks.
            for(boolean granted:new boolean[]{false,true}) for(int mana:new int[]{3,5,6,8}){
                var field=new ArrayList<Card>();
                for(int i=0;i<mana;i++)field.add(LandReference.land(p,4));
                p.getZone(ZoneType.Battlefield).setCards(field);
                for(int n=0;n<=4;n++) for(int spells:new int[]{0,1,2,4,6}){
                    var grave=new ArrayList<Card>();
                    for(int i=0;i<n;i++)grave.add(SearchReference.creature(p,"Unit"+i,2,false));
                    for(int i=0;i<spells;i++)grave.add(Card.fromPaperCard(cantrip,p));
                    p.getZone(ZoneType.Graveyard).setCards(grave);
                    if(granted)for(Card c:grave)c.getFirstSpellAbility().getRestrictions().setZone(ZoneType.Graveyard);
                    for(int phase=0;phase<3;phase++){
                        game.getPhaseHandler().devModeSet(phase==0?PhaseType.MAIN1:PhaseType.MAIN2,phase==2?q:p,false,14);
                        MyRandom.setRandom(new Random(7));
                        out.printf("%d %d %d %d %d %b%n",granted?1:0,mana,n,spells,phase,SpecialCardAi.YawgmothsWill.consider(p,sa));
                    }
                }
            }
        }
    }
}
