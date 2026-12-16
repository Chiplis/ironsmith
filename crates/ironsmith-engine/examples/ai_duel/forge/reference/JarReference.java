// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class JarReference extends Reference {
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Charge"));
            var p=game.getPlayers().get(0);
            game.getPhaseHandler().devModeSet(PhaseType.END_OF_TURN,game.getPlayers().get(1),false,8);
            var lines=java.nio.file.Files.readAllLines(java.nio.file.Path.of(args[0],"cardsfolder","b","brain_in_a_jar.txt"));
            var host=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
            var source=host.getSpellAbilities().stream().filter(sa->sa.getApi()==forge.game.ability.ApiType.Scry).findFirst().orElseThrow();
            source.setActivatingPlayer(p);
            var field=new ArrayList<Card>();
            field.add(host);
            for(int i=0;i<4;i++)field.add(CurveReference.card(p,0));
            p.getZone(ZoneType.Battlefield).setCards(field);
            for(String hand:List.of("-","12","D","A","I","RD","T1A","ADT","RAD","R"))
            for(String library:List.of("1","123","12R","A","T","AD","R1D3","-")){
                p.getZone(ZoneType.Hand).setCards(IntuitionReference.cards(p,hand));
                p.getZone(ZoneType.Library).setCards(IntuitionReference.cards(p,library));
                for(int seed:new int[]{7,4096})for(int phase=0;phase<4;phase++)for(int n=0;n<=5;n++){
                    game.getPhaseHandler().devModeSet(phase<2?PhaseType.MAIN2:PhaseType.END_OF_TURN,game.getPlayers().get(phase%2),false,8);
                    host.setCounters(forge.game.card.CounterEnumType.CHARGE,n);
                    source.setXManaCostPaid(0);
                    MyRandom.setRandom(new Random(seed));
                    var answer=SpellApiToAi.Converter.get(source).canPlayWithSubs(p,source);
                    out.printf("%s %s %d %d %d %d%n",hand,library,phase,n,seed,answer.willingToPlay()?source.getXManaCostPaid():-1);
                }
            }
        }
    }
}
