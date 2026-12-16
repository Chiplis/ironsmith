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

public class TutorReference extends Reference {
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        profile="Default";
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Intuition"));
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        var d=CardRules.fromScript(java.nio.file.Files.readAllLines(java.nio.file.Path.of(args[0],"cardsfolder","i","intuition.txt")));
        CardType.Constant.BASIC_TYPES.add("Island");
        p.getZone(ZoneType.Battlefield).setCards(ImprintReference.cards(p,"1111",true));
        var source=Card.fromPaperCard(new PaperCard(d,"TST",CardRarity.Common),p);
        var sa=source.getFirstSpellAbility();
        sa.setActivatingPlayer(p);
        try(var out=new PrintWriter(args[1])){
            for(String library:List.of("-","1","12","123","123456"))for(String hand:List.of("-","45")){
                p.getZone(ZoneType.Library).setCards(IntuitionReference.cards(p,library));
                var cards=IntuitionReference.cards(p,hand);
                cards.add(source);
                p.getZone(ZoneType.Hand).setCards(cards);
                for(var actor:List.of(p,q))for(var phase:List.of(PhaseType.UPKEEP,PhaseType.MAIN1,PhaseType.COMBAT_BEGIN,PhaseType.MAIN2,PhaseType.END_OF_TURN)){
                    game.getPhaseHandler().devModeSet(phase,actor,false,8);
                    MyRandom.setRandom(new Random(7));
                    sa.resetTargets();
                    sa.getSubAbility().resetTargets();
                    var answer=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    if(hand.equals("-")) {
                        MyRandom.setRandom(new Random(7));
                        var plays=((PlayerControllerAi)p.getController()).getAi().chooseSpellAbilityToPlay();
                        boolean cast=plays!=null&&!plays.isEmpty()&&plays.getFirst().getHostCard()==source;
                        if(cast!=answer.willingToPlay())throw new AssertionError("Controller and ChangeZoneAi disagree at "+phase);
                    }
                    out.printf("%s %s %d %s %d %s%n",library,hand,actor==p?0:1,phase.name(),answer.willingToPlay()?1:0,answer.decision());
                }
            }
        }
    }
}
