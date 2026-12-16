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

public class MoveReference extends Reference {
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
            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Counters"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var steps=List.of(PhaseType.MAIN1,PhaseType.MAIN2,PhaseType.END_OF_TURN);
            for(int k=0;k<6;k++){
                boolean plus=k%2==0,spell=k>=4;
                var counter=plus?forge.game.card.CounterEnumType.P1P1:forge.game.card.CounterEnumType.M1M1;
                var lines=new ArrayList<>(List.of("Name:Transfer Probe","ManaCost:2","Oracle:Move.",
                        spell?"Types:Instant":"Types:Creature",
                        (spell?"A:SP":"A:AB")+"$ MoveCounter | Cost$ 2 | CounterType$ "+(plus?"P1P1":"M1M1")+
                        " | CounterNum$ 1 | ValidTgts$ Creature | "+(spell?"TargetMin$ 2 | TargetMax$ 2":k<2?"Source$ Self":"Defined$ Self")+
                        " | SpellDescription$ Move a counter."));
                if(!spell)lines.add("PT:2/4");
                var card=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
                var sa=card.getSpellAbilities().stream().filter(s->s.getApi()==forge.game.ability.ApiType.MoveCounter).findFirst().orElseThrow();
                sa.setActivatingPlayer(p);
                p.getZone(ZoneType.Hand).setCards(spell?List.of(card):List.of());
                for(String own:List.of("-","2","5","24","42","15"))
                for(String opp:List.of("-","2","45","32"))
                for(int bits:new int[]{0,1,6,31,25,14}){
                    var mine=new ArrayList<Card>();
                    if(!spell)mine.add(card);
                    if(!own.equals("-"))mine.addAll(FightReference.army(p,own));
                    var all=new ArrayList<>(mine);
                    if(spell)all.add(0,card);
                    var enemy=opp.equals("-")?List.<Card>of():FightReference.army(q,opp);
                    all.addAll(enemy);
                    for(int i=0;i<all.size();i++)all.get(i).setCounters(counter,(bits>>i)&1);
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    q.getZone(ZoneType.Battlefield).setCards(enemy);
                    for(int phase=0;phase<3;phase++)for(int who=0;who<2;who++)for(int seed:new int[]{7,2048}){
                        game.getPhaseHandler().devModeSet(steps.get(phase),who==0?p:q,false,7);
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                        out.printf("%d %s %s %d %d %d %d %d%n",k,own,opp,bits,phase,who,seed,
                            play?all.indexOf(sa.getTargets().getFirstTargetedCard()):-1);
                    }
                }
            }
        }
    }
}
