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

public class ForageReference extends Reference {
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.ARTIFACT_TYPES.add("Food");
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
            var cost=new forge.game.cost.CostForage();
            var dm=new AiCostDecision(p,sa,false);
            for(int i=0;i<768;i++){
                int n=rng.nextInt(9),m=rng.nextInt(4);
                var field=new ArrayList<Card>();
                var grave=new ArrayList<Card>();
                var line=new StringBuilder();
                for(int j=0;j<n+m;j++){
                    int pow=rng.nextInt(6),tough=1+rng.nextInt(6),k=rng.nextInt(3);
                    var c=fixture(p,false,pow,tough,k==1?"Flying":"");
                    if(j<n){
                        if(k==2)c.setType(CardType.parse("Sorcery",false));
                        grave.add(c);
                    } else{
                        c.setType(CardType.parse(k==2?"Artifact - Food":"Artifact Creature - Food",false));
                        if(!c.getType().hasSubtype("Food"))throw new AssertionError();
                        field.add(c);
                    }
                    line.append(pow).append(tough).append(k);
                }
                p.getZone(ZoneType.Battlefield).setCards(field);
                p.getZone(ZoneType.Graveyard).setCards(grave);
                var payment=dm.visit(cost);
                out.printf("%d %s ",n,line.isEmpty()?"-":line);
                if(payment==null || payment.cards.isEmpty())out.print("-");
                else for(var c:payment.cards)out.print(field.contains(c)?n+field.indexOf(c):grave.indexOf(c));
                out.println();
            }
        }
    }
}
