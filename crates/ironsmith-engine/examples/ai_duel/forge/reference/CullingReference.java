// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.game.ability.AbilityFactory;
import forge.game.spellability.SpellAbility;
import forge.game.ability.effects.SkipPhaseEffect;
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

public class CullingReference extends ControlReference {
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

            for(String mode:List.of("Default","Experimental")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Generic"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                var ai=((PlayerControllerAi)p.getController()).getAi();
                for(String hand:List.of("LL","12","31","1L","L1","L1L","155","3A5","5H3","12345",
                    "B21A","LLL1","LL411","4L53","12345L","23LL31","L123135","LLLL3215","322154BLL","LW1P3E","WA3EE","LLLB1LA","LLLLLLL","1BLLA1"))
                for(int count=1;count<Math.min(hand.length(),5);count++)
                for(int lands=0;lands<=8;lands++){
                    var held=field(p,hand);
                    field(p,"L".repeat(lands));
                    p.getZone(ZoneType.Hand).setCards(held);
                    MyRandom.setRandom(new Random(7));
                    var discard=ai.getCardsToDiscard(count,null,null);
                    var order=new StringBuilder();
                    for(var card:discard)order.append(held.indexOf(card));
                    out.printf("%s %s %d %d %s %d%n",mode,hand,count,lands,order,MyRandom.getRandom().nextInt(100));
                }
            }
        }
    }
}
