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

public class StrikeReference extends Reference {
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
            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Combat damage"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DAMAGE,p,false,8);
            for(int flags=0;flags<4;flags++)for(int amount=1;amount<=10;amount++)
                for(int a=1;a<=5;a++)for(int b=1;b<=5;b++)for(int c=0;c<=4;c++){
                    var hitter=fixture(p,false,amount,5,(flags&1)==0?"":"Trample");
                    if((flags&2)!=0)hitter.addIntrinsicKeyword("Deathtouch");
                    p.getZone(ZoneType.Battlefield).setCards(List.of(hitter));
                    var blockers=new CardCollection();
                    blockers.add(fixture(q,false,a,a,""));
                    blockers.add(fixture(q,false,b,b,""));
                    if(c>0)blockers.add(fixture(q,false,6-c,c,""));
                    q.getZone(ZoneType.Battlefield).setCards(blockers);
                    var combat=new Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    combat.addAttacker(hitter,q);
                    for(var guard:blockers)combat.addBlocker(hitter,guard);
                    var split=p.getController().assignCombatDamage(hitter,blockers,null,amount,q,true);
                    out.printf("%d %d %d %d %d %d",flags,amount,a,b,c,split.getOrDefault(null,0));
                    for(var guard:blockers)out.print(" "+split.getOrDefault(guard,0));
                    out.println();
                }
        }
    }
}
