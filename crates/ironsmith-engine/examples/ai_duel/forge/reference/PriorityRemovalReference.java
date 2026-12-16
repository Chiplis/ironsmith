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

public class PriorityRemovalReference extends Reference {
    static Card creature(Player p,char ch){
        int size=ch=='U'?3:ch=='G'?6:ch=='I'?5:ch-'0';
        String keyword=switch(ch){
            case 'U' -> "";
            case 'I' -> "Indestructible";
            case 'G' -> "";
            default -> "Flying";
        };
        var unit=fixture(p,false,size,size,keyword);
        if(ch=='U')unit.addStaticAbility("Mode$ CantBlockBy | ValidAttacker$ Creature.Self | Description$ CARDNAME can't be blocked.");
        return unit;
    }
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Removal"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var d=CardRules.fromScript(List.of("Name:Remove","Types:Sorcery","ManaCost:3",
                    "A:SP$ Destroy | ValidTgts$ Creature | SpellDescription$ Destroy.","Oracle:Destroy."));
                var source=Card.fromPaperCard(new PaperCard(d,"TST",CardRarity.Common),p);
                p.getZone(ZoneType.Hand).setCards(List.of(source));
                game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
                var sa=source.getFirstSpellAbility();
                sa.setActivatingPlayer(p);
                for(String board:List.of("G1","2G","G12","G321","G1234","G4U","G3U","IU","I2G","G12U","G4","G2U4")){
                    var creatures=new ArrayList<Card>();
                    for(char c:board.toCharArray()){
                        var unit=creature(q,c);
                        unit.setSickness(false);
                        creatures.add(unit);
                    }
                    q.getZone(ZoneType.Battlefield).setCards(creatures);
                    for(int seed:new int[]{7,4096})for(int defense=0;defense<5;defense++)for(int life:new int[]{3,6,7,8,9,20}){
                        var blocker=fixture(p,false,1,1,defense==3?"Flying":defense==4?"Reach":"");
                        blocker.setTapped(defense==2);
                        p.getZone(ZoneType.Battlefield).setCards(defense==0?List.of():List.of(blocker));
                        if(defense>0 && board.contains("U") && forge.game.combat.CombatUtil.canBlock(creatures.get(board.indexOf("U")),blocker,true))
                            throw new AssertionError("Unblockable fixture can be blocked");
                        p.setLife(life,null);
                        MyRandom.setRandom(new Random(seed));
                        sa.resetTargets();
                        var answer=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        out.printf("%s %s %d %d %d %d%n",name,board,defense,life,seed,answer.willingToPlay()?creatures.indexOf(sa.getTargets().getFirstTargetedCard()):-1);
                    }
                }
            }
        }
    }
}
