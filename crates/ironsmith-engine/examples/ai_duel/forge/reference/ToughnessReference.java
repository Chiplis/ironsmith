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

public class ToughnessReference extends Reference {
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

            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Damage"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.COMBAT_BEGIN,p,false,5);
            var ability=CardRules.fromScript(List.of("Name:Shield","Types:Enchantment","ManaCost:3",
                "S:Mode$ CombatDamageToughness | ValidCard$ Creature.YouCtrl | Description$ Shield.",
                "Oracle:Each creature you control assigns combat damage equal to its toughness rather than its power."));
            var shield=Card.fromPaperCard(new PaperCard(ability,"TST",CardRarity.Common),p);
            var eval=new CreatureEvaluator();
            var keywords=List.of("","Trample","Double strike","Flying","Defender","Vigilance","First strike","Lifelink");
            for(int power=0;power<=5;power++)for(int t=1;t<=6;t++)for(int k=0;k<keywords.size();k++){
                var a=fixture(p,false,power,t,keywords.get(k));
                var b=fixture(q,false,power,t,keywords.get(k));
                p.getZone(ZoneType.Battlefield).setCards(List.of(shield,a));
                q.getZone(ZoneType.Battlefield).setCards(List.of(b));
                if(a.getNetCombatDamage()!=t||b.getNetCombatDamage()!=power)throw new AssertionError();
                out.printf("%d %d %d %d %d%n",power,t,k,eval.evaluateCreature(a),eval.evaluateCreature(b));
            }
        }
    }
}
