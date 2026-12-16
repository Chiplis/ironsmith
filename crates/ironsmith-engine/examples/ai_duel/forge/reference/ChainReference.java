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

public class ChainReference extends Reference {
    static Card spell(Player p, boolean acid){
        String target=acid?"Destroy | ValidTgts$ Permanent.nonCreature":"Discard | ValidTgts$ Player | NumCards$ 2 | Mode$ TgtChoose";
        String logic=acid?"ChainOfAcid":"ChainOfSmog";
        var rules=CardRules.fromScript(List.of("Name:Chain","ManaCost:2","Types:Sorcery",
            "A:SP$ "+target+" | Cost$ 2 | SubAbility$ DBCopy | SpellDescription$ Chain.",
            "SVar:DBCopy:DB$ CopySpellAbility | Defined$ Parent | Controller$ "+(acid?"TargetedController":"TargetedPlayer")+
            " | Optional$ True | AILogic$ "+logic+" | MayChooseTarget$ True","Oracle:Chain."));
        return Card.fromPaperCard(new PaperCard(rules,"TST",CardRarity.Common),p);
    }
    static ArrayList<Card> lands(Player p,int count){
        var list=new ArrayList<Card>();
        for(int i=0;i<count;i++)list.add(LandReference.land(p,4));
        return list;
    }
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        profile="Default";
        var entries=List.of(registered("A"),registered("B"),registered("C"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Chain"));
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        var r=game.getPlayers().get(2);
        game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,5);
        try(var out=new PrintWriter(args[1])){
            for(boolean acid:new boolean[]{true,false}){
                var source=spell(p,acid);
                var sa=source.getSpellAbilities().getFirst();
                sa.setActivatingPlayer(p);
                var sub=sa.getSubAbility();
                sub.setActivatingPlayer(p);
                var zone=acid?ZoneType.Battlefield:ZoneType.Hand;
                for(int a=0;a<=9;a++)for(int b=0;b<=5;b++)for(int c=0;c<=3;c++){
                    var objects=lands(q,b);
                    if(acid)objects.add(CurveReference.card(q,1));
                    p.getZone(zone).setCards(lands(p,a));
                    q.getZone(zone).setCards(objects);
                    r.getZone(zone).setCards(lands(r,c));
                    sa.resetTargets();
                    sub.resetTargets();
                    MyRandom.setRandom(new Random(7));
                    boolean ok=SpellApiToAi.Converter.get(sub).chkDrawback(p,sub).willingToPlay();
                    String answer="-";
                    if(ok){
                        var target=acid?sub.getTargets().getTargetCards().getFirst().getController():
                            sa.getTargets().getTargetPlayers().iterator().next();
                        answer=target==q?"B":"C";
                    }
                    boolean confirm=SpellApiToAi.Converter.get(sub).confirmAction(p,sub,null,"",Map.of());
                    out.printf("%s %d %d %d %s %d%n",acid?"land":"hand",a,b,c,answer,confirm?1:0);
                }
            }
        }
    }
}
