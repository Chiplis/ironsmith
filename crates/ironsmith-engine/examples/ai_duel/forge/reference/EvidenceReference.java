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

public class EvidenceReference extends Reference {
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
            var game=new Game(entries,rules,new Match(rules,entries,"Payment"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,5);
            var rng=new Random(56);
            var brain=(PlayerControllerAi)p.getController();
            var spell=fixture(p,false,1,1,"");
            var sa=forge.game.ability.AbilityFactory.getAbility("SP$ Draw | Defined$ You | Cost$ 2 U | NumCards$ 1 | SpellDescription$ Probe.",spell);
            sa.setActivatingPlayer(p);
            for(int i=0;i<1536;i++){
                var grave=new forge.game.card.CardCollection();
                var sequence=new StringBuilder();
                int required=1+rng.nextInt(12),n=1+rng.nextInt(9);
                for(int j=0;j<n;j++){
                    int value=rng.nextInt(8);
                    var c=fixture(p,false,2,2,"");
                    c.setManaCost(forge.card.mana.ManaCost.get(value));
                    grave.add(c);
                    sequence.append(value);
                }
                p.getZone(ZoneType.Graveyard).setCards(grave);
                var chosen=ComputerUtil.chooseCollectEvidence(p,null,spell,required,sa,false);
                out.printf("%d %s ",required,sequence);
                if(chosen==null)out.print("-");
                else for(var c:chosen)out.print(grave.indexOf(c));
                out.println();
            }
        }
    }
}
