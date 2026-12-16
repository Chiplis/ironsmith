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

public class PaymentReference extends Reference {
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
                int n=1+rng.nextInt(9),generic=rng.nextInt(6),phase=rng.nextInt(4);
                var board=new forge.game.card.CardCollection();
                var grave=new forge.game.card.CardCollection();
                var line=new StringBuilder();
                for(int j=0;j<n;j++){
                    int pow=rng.nextInt(6), def=1+rng.nextInt(6),k=rng.nextInt(5);
                    var c=fixture(p,false,pow,def,k==3?"Flying":"");
                    c.setColor(ColorSet.fromNames(new String[]{"U","G","R","U","G"}[k]));
                    if(k==1)c.setType(CardType.parse("Artifact",false));
                    else if(k==2)c.setType(CardType.parse("Artifact Creature",false));
                    if(k==4)c.addSpellAbility(forge.game.ability.AbilityFactory.getAbility("AB$ Mana | Cost$ T | Produced$ G | SpellDescription$ Tap.",c));
                    c.setSickness(false);
                    board.add(c);
                    var d=fixture(p,false,pow,def,k==3?"Flying":"");
                    if(k==1)d.setType(CardType.parse("Artifact",false));
                    grave.add(d);
                    line.append(pow).append(def).append(k);
                }
                game.getPhaseHandler().devModeSet(phase%2==0?PhaseType.MAIN1:PhaseType.MAIN2,phase<2?p:q,false,5);
                p.getZone(ZoneType.Battlefield).setCards(board);
                p.getZone(ZoneType.Graveyard).setCards(grave);
                out.printf("%d %d %s ",phase,generic,line);
                var chosen=brain.chooseCardsToDelve(generic,new forge.game.card.CardCollection(grave));
                if(chosen.isEmpty())out.print("-");
                for(var c:chosen)out.print(grave.indexOf(c));
                var mana=new forge.card.mana.ManaCost(new forge.card.mana.ManaCostParser(generic+" U G U"));
                for(int type=0;type<2;type++){
                    var pool=new forge.game.card.CardCollection();
                    for(var c:board)if(type==0?c.isCreature():c.isArtifact())pool.add(c);
                    var payment=brain.chooseCardsForConvokeOrImprovise(sa,mana,pool,type==1,type==0,null);
                    out.print(" ");
                    if(payment.isEmpty())out.print("-");
                    for(var c:board)if(payment.containsKey(c))out.print(board.indexOf(c));
                }
                out.println();
            }
        }
    }
}
