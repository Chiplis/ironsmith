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

public class StallReference extends Reference {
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
                var game=new Game(entries,rules,new Match(rules,entries,"Stalemates"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,5);
                var pairs=List.of(":", "Vigilance:","Lifelink:", "Flying:Reach", "Trample:", "Deathtouch:", "First strike:", "Double strike:", "Indestructible:","First strike:First strike",":Defender",":Deathtouch");
                for(int k=0;k<pairs.size();k++)for(int power=1;power<=4;power++)for(int t=2;t<=5;t++)for(int b=0;b<t;b++){
                    var kw=pairs.get(k).split(":",-1);
                    var a=fixture(p,false,power,t,kw[0]);
                    var d=fixture(q,false,b,power+1,kw[1]);
                    a.setSickness(false);
                    d.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(a));
                    q.getZone(ZoneType.Battlefield).setCards(List.of(d));
                    MyRandom.setRandom(new Random(7));
                    var combat=new Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    p.getController().declareAttackers(p,combat);
                    out.printf("%s %d %d %d %d %d%n",mode,k,power,t,b,combat.isAttacking(a)?1:0);
                }
            }
        }
    }
}
