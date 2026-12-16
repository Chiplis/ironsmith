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

public class ExertReference extends Reference {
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
            var game=new Game(entries,rules,new Match(rules,entries,"Exert"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,5);
            for(int kind=0;kind<4;kind++)for(int flags=0;flags<8;flags++){
                var lines=new ArrayList<>(List.of("Name:Probe","Types:Creature","ManaCost:2","PT:2/2","Oracle:Probe."));
                if((flags&1)!=0)lines.add("K:Vigilance");
                if((flags&2)!=0)lines.add("SVar:EndOfTurnLeavePlay:True");
                lines.add("S:Mode$ OptionalAttackCost | ValidCard$ Card.Self | Trigger$ Pay | Cost$ Exert<1/CARDNAME> | Description$ You may exert CARDNAME as it attacks.");
                lines.add("SVar:Pay:DB$ "+List.of(
                    "Pump | Defined$ Self | NumAtt$ +2 | NumDef$ +2",
                    "Pump | ValidTgts$ Creature | NumAtt$ -2 | NumDef$ -2 | IsCurse$ True",
                    "DealDamage | ValidTgts$ Creature.OppCtrl | NumDmg$ 4",
                    "UntapAll | ValidCards$ Creature.YouCtrl+StrictlyOther"
                ).get(kind)+" | SpellDescription$ When you do, test.");
                if(kind==3)lines.addAll(List.of("SVar:AIExertCondition:NumCreats GE3","SVar:NumCreats:Count$Valid Creature.YouCtrl+tapped"));
                var a=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"???",CardRarity.Common),p);
                if(kind==3 && !a.hasSVar("AIExertCondition"))throw new AssertionError();
                if(a.getStaticAbilities().isEmpty())throw new AssertionError();
                a.setSickness(false);
                if((flags&4)!=0)a.setTapped(true);
                for(int count=0;count<=4;count++)for(int enemies=0;enemies<=2;enemies++)for(int untap=0;untap<2;untap++){
                    var army=SpellReference.cards(p,count);
                    for(var c:army)c.setTapped(true);
                    army.add(a);
                    if(untap==1){
                        var helper=fixture(p,true,0,0,"");
                        helper.setSVar("UntapsEachOtherPlayerTurn","Creature.YouCtrl");
                        army.add(helper);
                    }
                    p.getZone(ZoneType.Battlefield).setCards(army);
                    q.getZone(ZoneType.Battlefield).setCards(SpellReference.cards(q,enemies));
                    out.printf("%d %d %d %d %d ",kind,flags,count,enemies,untap);
                    for(int aggression=0;aggression<=6;aggression++)
                        out.print(AiAttackController.exertAttackers(List.of(a),aggression).isEmpty()?"0":"1");
                    out.println();
                }
            }
        }
    }
}
