// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.ability.AbilityFactory;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class GangReference extends Reference {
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
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Gang"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,8);
                for(int life:List.of(10,20))for(int a=2;a<=6;a++) for(int first=1;first<a;first++)for(int second=1;second<=first;second++)for(int third=0;third<=second;third++){
                    var attacker=fixture(p,false,a,a,"");
                    attacker.setManaCost(forge.card.mana.ManaCost.get(a));
                    p.getZone(ZoneType.Battlefield).setCards(List.of(attacker));
                    attacker.setSickness(false);
                    var group=new ArrayList<Card>();
                    for(int size:List.of(first,second,third)){
                        if(size==0)continue;
                        var guard=fixture(q,false,size,size,"");
                        guard.setManaCost(forge.card.mana.ManaCost.get(size));
                        group.add(guard);
                    }
                    q.getZone(ZoneType.Battlefield).setCards(group);
                    q.setLife(life,null);
                    for(var c:group)c.setSickness(false);
                    var combat=new forge.game.combat.Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    MyRandom.setRandom(new Random(7));
                    boolean killed=ComputerUtilCard.canBeBlockedProfitably(q,attacker,true);
                    MyRandom.setRandom(new Random(7));
                    p.getController().declareAttackers(p,combat);
                    boolean attack=combat.isAttacking(attacker);
                    if(!attack)combat.addAttacker(attacker,q);
                    game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_BLOCKERS,p,false,8);
                    MyRandom.setRandom(new Random(7));
                    q.getController().declareBlockers(q,combat);
                    int mask=combat.getBlockers(attacker).stream().mapToInt(card->1<<group.indexOf(card)).sum();
                    game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,8);
                    out.printf("%s %d %d %d %d %d %d %d %d%n",mode,life,a,first,second,third,killed?1:0,attack?1:0,mask);
                }
            }
        }
    }
}
