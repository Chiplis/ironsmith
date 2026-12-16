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

public class ScarabReference extends Reference {
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        profile="Default";
        var patterns=List.of("-","1","41","51","215","376","6","43","11","5");
        try(var out=new PrintWriter(args[1])){
            for(int team:new int[]{0,1}) {
                var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D"));
                if(team==1) for(int i=0;i<4;i++) entries.get(i).setTeamNumber(i/2);
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Exile"));
                var players=game.getPlayers();
                for(int i=0;i<4;i++){
                    var p=players.get(i);
                    var host=ImprintReference.source(p);
                    var sa=host.getSpellAbilities().stream().filter(x->x.getApi()==forge.game.ability.ApiType.ChangeZone).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    for(String mine:patterns)for(String one:patterns)for(String two:List.of("-","4","565","31")){
                        var names=List.of(mine,one,two,"6");
                        var all=new ArrayList<Card>();
                        for(int j=0;j<4;j++){
                            var owner=players.get((i+j)%4);
                            var cards=ImprintReference.cards(owner,names.get(j),false);
                            owner.getZone(ZoneType.Graveyard).setCards(cards);
                            all.addAll(cards);
                        }
                        var answer=SpecialCardAi.TheScarabGod.consider(p,sa);
                        out.printf("%d %d %s %s %s %d%n",team,i,mine,one,two,
                            answer.willingToPlay()?all.indexOf(sa.getTargets().getFirstTargetedCard()):-1);
                    }
                }
            }
        }
    }
}
