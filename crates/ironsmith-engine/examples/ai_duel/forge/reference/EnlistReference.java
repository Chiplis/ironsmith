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

public class EnlistReference extends Reference {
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
            var game=new Game(entries,rules,new Match(rules,entries,"Enlist"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,5);
            var rng=new Random(45);
            var cost=new forge.game.cost.CostEnlist("1","Creature","Creature");
            for(int i=0;i<1536;i++){
                int n=1+rng.nextInt(5),m=rng.nextInt(7);
                var cards=new ArrayList<Card>();
                var combat=new Combat(p);
                game.getPhaseHandler().setCombat(combat);
                var line=new StringBuilder();
                for(int j=0;j<n+m;j++){
                    int pow=rng.nextInt(6), def=1+rng.nextInt(6);
                    int k=rng.nextInt(4);
                    var c=fixture(p,false,pow,def,List.of("","Flying","Trample","First Strike").get(k));
                    c.setSickness(false);
                    cards.add(c);
                    line.append(pow).append(def).append(k);
                }
                p.getZone(ZoneType.Battlefield).setCards(cards);
                for(int j=0;j<n;j++)combat.addAttacker(cards.get(j),q);
                if(forge.game.cost.CostEnlist.getCardsForEnlisting(p).size()!=m)throw new AssertionError();
                var sa=forge.game.ability.AbilityFactory.getAbility("AB$ Pump | Defined$ Self | Cost$ 0 | NumAtt$ 1 | SpellDescription$ Probe.",cards.get(0));
                sa.setActivatingPlayer(p);
                var choices=((PlayerControllerAi)p.getController()).enlistAttackers(cards.subList(0,n));
                var dm=new AiCostDecision(p,sa,false);
                out.printf("%d %s ",n,line);
                if(choices.isEmpty())out.print("-");
                for(var a:cards.subList(0,n)){
                    if(!choices.contains(a))continue;
                    var helper=dm.visit(cost).cards.getFirst();
                    out.print(""+cards.indexOf(a)+(cards.indexOf(helper)-n));
                    helper.setTapped(true);
                }
                out.println();
            }
        }
    }
}
