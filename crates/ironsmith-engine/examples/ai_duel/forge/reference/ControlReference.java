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

public class ControlReference extends Reference {
    static List<Card> field(Player owner,String group){
        var cards=new ArrayList<Card>();
        for(char k:group.toCharArray()){
            if(k=='-')continue;
            if(Character.isDigit(k)&&k!='0'){
                cards.add(CurveReference.card(owner,k-'0'));
            }else if(k=='D'||k=='I'){
                cards.add(FightReference.army(owner,String.valueOf(k)).get(0));
            }else{
                var lines=new ArrayList<>(List.of("Name:Probe"+k,"Oracle:Test."));
                switch(k){
                    case 'W'->lines.addAll(List.of("ManaCost:3","Types:Planeswalker","Loyalty:5"));
                    case 'P'->lines.addAll(List.of("ManaCost:5","Types:Planeswalker","Loyalty:2"));
                    case 'B'->lines.addAll(List.of("ManaCost:1","Types:Artifact"));
                    case 'H'->lines.addAll(List.of("ManaCost:11","Types:Artifact"));
                    case 'A'->lines.addAll(List.of("ManaCost:7","Types:Artifact"));
                    case 'E'->lines.addAll(List.of("ManaCost:8","Types:Enchantment"));
                    case '0'->lines.addAll(List.of("ManaCost:5","Types:Creature","PT:0/6"));
                    case 'F'->lines.addAll(List.of("ManaCost:3","Types:Creature","PT:5/5","K:Defender"));
                    case 'L'->lines.addAll(List.of("ManaCost:no cost","Types:Basic Land Forest"));
                    default->throw new AssertionError(k);
                }
                cards.add(Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner));
            }
        }
        owner.getZone(ZoneType.Battlefield).setCards(cards);
        return cards;
    }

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
            field(p,"5P");
            var phases=List.of(PhaseType.MAIN1,PhaseType.COMBAT_BEGIN,PhaseType.COMBAT_DECLARE_ATTACKERS,PhaseType.COMBAT_DECLARE_BLOCKERS,PhaseType.MAIN2);
            for(int k=0;k<4;k++){
                var card=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                    "Name:Steal","ManaCost:1","Types:Instant",
                    "A:SP$ GainControl | Cost$ 1 | ValidTgts$ "+(k<2?"Creature":"Permanent")+(k%2==1?" | LoseControl$ EOT":"")+" | SpellDescription$ Steal.",
                    "Oracle:Steal.")),"TST",CardRarity.Common),p);
                p.getZone(ZoneType.Hand).setCards(List.of(card));
                var sa=card.getFirstSpellAbility();
                sa.setActivatingPlayer(p);
                for(String a:List.of("-","0","F","0F1","4","2D5","A3","IEW","AE","L","WP","15P"))
                for(String b:List.of("-","1","4","I","A","W","2D","L")){
                    var all=field(q,a);
                    all.addAll(field(r,b));
                    for(int phase=0;phase<phases.size();phase++)for(int turn=0;turn<2;turn++){
                        var ph=game.getPhaseHandler();
                        ph.devModeSet(phases.get(phase),turn==0?p:q,false,7);
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(7));
                        boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                        out.printf("%d %s %s %d %d %d%n",k,a,b,phase,turn,play?all.indexOf(sa.getTargets().getFirstTargetedCard()):-1);
                    }
                }
            }
        }
    }
}
