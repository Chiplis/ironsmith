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

public class RedirectReference extends Reference {
    static class Probe extends forge.ai.ability.ChangeCombatantsAi {
        boolean trigger(Player p,forge.game.spellability.SpellAbility sa, boolean mandatory){
            return doTriggerNoCost(p,sa,mandatory).willingToPlay();
        }
    }
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){

            profile="Default";
            var random=new Random(24);
            var handler=new Probe();
            for(int team=0;team<3;team++){
                int size=team==2?2:4;
                var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D")).subList(0,size);
                if(team==1)for(int i=0;i<size;i++)entries.get(i).setTeamNumber(i/2);
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Reselect"));
                var players=game.getPlayers();
                for(int owner=0;owner<size;owner++){
                    var ctrl=players.get(owner);
                    game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,ctrl,false,6);
                    var card=TrickReference.creature(ctrl,2,"");
                    ctrl.getZone(ZoneType.Battlefield).setCards(List.of(card));
                    var sa=forge.game.ability.AbilityFactory.getAbility(
                        "DB$ ChangeCombatants | Defined$ Self | AILogic$ WeakestOppExceptCtrl | Attacking$ Player.OpponentOf CardController",card);
                    for(int seat=0;seat<size;seat++){
                        var p=players.get(seat);
                        sa.setActivatingPlayer(p);
                        for(int mask=1;mask<(1<<size);mask++){
                            var options=new ArrayList<Player>();
                            for(int i=0;i<size;i++){
                                var q=players.get(i);
                                q.setLife(random.nextInt(4)+1,null);
                                if((mask&(1<<i))!=0)options.add(q);
                            }
                            var result=handler.chooseSingleEntity(p,sa,options,true,p,Map.of());
                            out.printf("%d %d %d %d",team,owner,seat,mask);
                            for(var q:players)out.print(" "+q.getLife());
                            if(size==2)out.print(" 0 0");
                            out.printf(" %d %d %d %d%n",players.indexOf(result),
                                handler.chkDrawback(p,sa).willingToPlay()?1:0,
                                handler.trigger(p,sa,false)?1:0,handler.trigger(p,sa,true)?1:0);
                        }
                    }
                }
            }
        }
    }
}
