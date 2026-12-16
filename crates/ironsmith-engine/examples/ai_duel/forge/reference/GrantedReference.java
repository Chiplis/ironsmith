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

public class GrantedReference extends Reference {
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        profile="Default";
        try(var out=new PrintWriter(args[1])){
            for(int team:new int[]{0,1}) {
                var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D"));
                if(team==1) for(int i=0;i<4;i++) entries.get(i).setTeamNumber(i/2);
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Granted"));
                var players=game.getPlayers();
                for(int i=0;i<4;i++)for(int seat=0;seat<4;seat++)
                for(int a=0;a<8;a++)for(int b=0;b<8;b++){
                    var p=players.get(i);
                    var q=players.get(seat);
                    game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,7);
                    var fighter=unit(p,a);
                    var host=unit(q,b);
                    for(int n=0;n<4;n++){
                        var board=new ArrayList<Card>();
                        if(n==i)board.add(fighter);
                        if(n==seat)board.add(host);
                        players.get(n).getZone(ZoneType.Battlefield).setCards(board);
                    }
                    var sa=forge.game.ability.AbilityFactory.getAbility("DB$ Fight | Defined$ Self | ExtraDefined$ OriginalHost | SpellDescription$ Fight.",fighter);
                    sa.setCardState(host.getCurrentState());
                    sa.setActivatingPlayer(p);
                    if(sa.getOriginalHost()!=host || sa.getHostCard()!=fighter)throw new AssertionError();
                    MyRandom.setRandom(new Random(7));
                    boolean result=SpecialCardAi.GrothamaAllDevouring.consider(p,sa);
                    out.printf("%d %d %d %d %d %d%n",team,i,seat,a,b,result?1:0);
                }
            }
        }
    }
    static Card unit(Player p,int n){
        int[] power={1,3,5,4,1,5,6,10}, toughness={1,3,5,2,7,3,6,8};
        return fixture(p,false,power[n],toughness[n],n==5?"Indestructible":n==6?"Flying":"");
    }
}
