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

public class ArenaReference extends Reference {
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        profile="Default";
        var entries=List.of(registered("A"),registered("B"),registered("C"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Arena"));
        var players=game.getPlayers();
        var p=players.get(0);
        var q=players.get(1);
        var r=players.get(2);
        var source=CurveReference.card(p,2);
        var sa=forge.game.ability.AbilityFactory.getAbility("AB$ Tap | Cost$ 3 T | ValidTgts$ Creature.YouCtrl | AILogic$ Arena | SpellDescription$ Fight.",source);
        sa.setActivatingPlayer(p);
        var patterns=List.of("-","1","2","4","5","V","D","I","T","24","D2","31I","142");
        try(var out=new PrintWriter(args[1])){
            for(String mine:patterns)for(String one:patterns)for(String two:List.of("-","4","21","3D")){
                var own=FightReference.army(p,mine);
                p.getZone(ZoneType.Battlefield).setCards(own);
                q.getZone(ZoneType.Battlefield).setCards(FightReference.army(q,one));
                r.getZone(ZoneType.Battlefield).setCards(FightReference.army(r,two));
                for(int turn:new int[]{0,1,2,3}){
                    var actor=players.get(Math.min(2,turn));
                    game.getPhaseHandler().devModeSet(turn==3?PhaseType.MAIN2:PhaseType.END_OF_TURN,actor,false,8);
                    sa.resetTargets();
                    boolean play=SpecialCardAi.Arena.consider(p,sa).willingToPlay();
                    out.printf("%s %s %s %d %d%n",mine,one,two,turn,
                        play?own.indexOf(sa.getTargets().getFirstTargetedCard()):-1);
                }
            }
        }
    }
}
