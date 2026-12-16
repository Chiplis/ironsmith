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

public class TrampleReference extends Reference {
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
                var game=new Game(entries,rules,new Match(rules,entries,"Trample"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,5);
                for(int power=2;power<=5;power++)for(int t=1;t<=4;t++)for(int b=1;b<=5;b++)
                for(int defense=1;defense<power;defense++)for(int seed:new int[]{7,4096}){
                    var a=fixture(p,false,power,t,"Trample");
                    var d=fixture(q,false,b,defense,"");
                    a.setSickness(false);
                    d.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(a));
                    q.getZone(ZoneType.Battlefield).setCards(List.of(d));
                    MyRandom.setRandom(new Random(seed));
                    var combat=new Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    p.getController().declareAttackers(p,combat);
                    out.printf("%s %d %d %d %d %d %d%n",mode,seed,power,t,b,defense,combat.isAttacking(a)?1:0);
                }
            }
        }
    }
}
