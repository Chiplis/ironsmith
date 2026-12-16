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

public class TakeReference extends ControlReference {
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
            var entries=List.of(registered("A"),registered("B"),registered("C"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Control"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var r=game.getPlayers().get(2);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
            var fields=List.of("-","0","F","0F1","4","2D5","A3","IEW","AE","L","WP","15P","2L1","W1L","AIL","3W3","HA","BH");
            for(int k=0;k<6;k++){
                boolean exchange=k>=4;
                boolean creature=k<2;
                String valid=k==5?"Artifact":creature?"Creature":"Permanent";
                String min=k%2==0||exchange?"2":"0";
                String max=k%2==0||exchange?"2":"3";
                var card=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                    "Name:Take","ManaCost:1","Types:Sorcery",
                    "A:SP$ "+(exchange?"ExchangeControl":"GainControl")+" | Cost$ 1 | ValidTgts$ "+valid
                        +" | TargetMin$ "+min+" | TargetMax$ "+max+" | SpellDescription$ Take.",
                    "Oracle:Take.")),"TST",CardRarity.Common),p);
                p.getZone(ZoneType.Hand).setCards(List.of(card));
                var sa=card.getFirstSpellAbility();
                sa.setActivatingPlayer(p);
                for(String mine:exchange?List.of("1","1A","WL","E","F4","0F","AE1","L","A","W2LP","D3","L1","BA","W1B"):List.of("5P")){
                    var own=field(p,mine);
                    for(String a:fields)for(String b:exchange?List.of("-","2","A"):List.of("-","1","4","I","A","W","2D","L")){
                        var all=new ArrayList<>(own);
                        all.addAll(field(q,a));
                        all.addAll(field(r,b));
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(7));
                        boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                        out.printf("%d %s %s %s",k,mine,a,b);
                        if(play)for(Card target:sa.getTargets().getTargetCards())out.print(" "+all.indexOf(target));
                        out.println();
                    }
                }
            }
        }
    }
}
