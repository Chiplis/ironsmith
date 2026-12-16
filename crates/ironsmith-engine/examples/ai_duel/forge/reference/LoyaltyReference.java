// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CounterEnumType;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class LoyaltyReference extends Reference {
    static ArrayList<Card> army(Player p,String text) {
        var cards=new ArrayList<Card>();
        for(char c:text.toCharArray()){
            if(c=='-')continue;
            int mv=Character.isDigit(c)?c-'0':c=='Z'?0:c=='B'?5:2;
            int power=Character.isDigit(c)?mv:switch(c){case 'B'->2;case 'Z'->1;case 'L'->6;case 'O'->0;default->3;};
            var cost=c=='Z'||c=='C' ? ""+mv : (mv>1?""+(mv-1):"")+" W";
            var lines=new ArrayList<>(List.of("Name:Unit"+c,"Types:Creature"+(c=='D'?" Dragon":""),
                "PT:"+power+"/"+power,"ManaCost:"+cost.trim(),"Oracle:Unit."));
            if(c=='I')lines.add("K:Indestructible");
            if(c=='F')lines.add("K:Flying");
            var unit=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
            if(c=='D'&&!unit.getType().hasStringType("Dragon"))throw new AssertionError("Dragon subtype");
            cards.add(unit);
        }
        return cards;
    }
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.CREATURE_TYPES.add("Dragon");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            var players=List.of(registered("A"),registered("B"),registered("C"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(players,rules,new Match(rules,players,"Loyalty"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var r=game.getPlayers().get(2);
            var lines=List.of("Name:Guide","ManaCost:8","Types:Planeswalker","Loyalty:7","Oracle:Guide.",
                "A:AB$ DealDamage | Cost$ AddCounter<2/LOYALTY> | Planeswalker$ True | ValidTgts$ Any | NumDmg$ 3 | SpellDescription$ Burn.",
                "A:AB$ ChangeZoneAll | Cost$ SubCounter<X/LOYALTY> | Planeswalker$ True | ChangeType$ Permanent.nonColorless+cmcLEX | Origin$ Battlefield | Destination$ Exile | SpellDescription$ Sweep.",
                "A:AB$ ChangeZone | Cost$ SubCounter<X/LOYALTY> | Planeswalker$ True | Origin$ Graveyard | Destination$ Battlefield | ValidTgts$ Creature.YouOwn | TgtZone$ Graveyard | SpellDescription$ Reanimate.",
                "A:AB$ Pump | Cost$ AddCounter<1/LOYALTY> | Planeswalker$ True | ValidTgts$ Creature.Other+YouCtrl | TargetMin$ 0 | TargetMax$ 1 | SpellDescription$ Protect.",
                "SVar:X:Count$xPaid");
            var host=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
            var acts=host.getSpellAbilities().stream().filter(a->a.isActivatedAbility()).toList();
            for(var a:acts)a.setActivatingPlayer(p);
            var sweep=acts.get(1);
            var revive=acts.get(2);
            var pump=acts.get(3);
            game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,7);
            for(String set:List.of("-","1","3","Z","O","LI","CB","B2","2B","52","13I","41F","64","3D","D2D","BOI")){
                var mine=army(p,set);
                var field=new ArrayList<>(mine);
                field.add(host);
                p.getZone(ZoneType.Battlefield).setCards(field);
                var grave=army(p,set);
                p.getZone(ZoneType.Graveyard).setCards(grave);
                for(int loyalty=1;loyalty<=8;loyalty++){
                    host.setCounters(CounterEnumType.LOYALTY,loyalty);
                    MyRandom.setRandom(new Random(7));
                    revive.resetTargets();
                    boolean pick=SpecialCardAi.SorinVengefulBloodlord.consider(p,revive).willingToPlay();
                    pump.resetTargets();
                    SpecialCardAi.GideonBlackblade.consider(p,pump);
                    int ally=mine.indexOf(pump.getTargets().getFirstTargetedCard());
                    pump.resetTargets();
                    boolean offer=SpecialCardAi.SarkhanTheMad.considerMakeDragon(p,pump).willingToPlay();
                    boolean dig=SpecialCardAi.SarkhanTheMad.considerDig(p,pump).willingToPlay();
                    q.setLife(loyalty,null);
                    boolean burn=SpecialCardAi.SarkhanTheMad.considerUltimate(p,pump,q);
                    out.printf("P %s %d %d %d %d %d %d %d%n",set,loyalty,
                        pick?grave.indexOf(revive.getTargets().getFirstTargetedCard()):-1,
                        pick?revive.getXManaCostPaid():-1,ally,offer?mine.indexOf(pump.getTargets().getFirstTargetedCard()):-1,dig?1:0,burn?1:0);
                }
            }
            q.setLife(20,null);
            for(String self:List.of("-","2","5","13","C","I4"))for(String one:List.of("-","1","2","4","41","22","24","56","IC","CF","L","3I","26"))for(String two:List.of("-","1","5")){
                var field=army(p,self);
                field.add(host);
                p.getZone(ZoneType.Battlefield).setCards(field);
                q.getZone(ZoneType.Battlefield).setCards(army(q,one));
                r.getZone(ZoneType.Battlefield).setCards(army(r,two));
                for(int loyalty=1;loyalty<=8;loyalty++){
                    host.setCounters(CounterEnumType.LOYALTY,loyalty);
                    MyRandom.setRandom(new Random(7));
                    boolean use=SpecialCardAi.UginTheSpiritDragon.considerPWAbilityPriority(p,sweep,ZoneType.Battlefield,null,null);
                    out.printf("U %s %s %s %d %d%n",self,one,two,loyalty,use?sweep.getXManaCostPaid():-1);
                }
            }
        }
    }
}
