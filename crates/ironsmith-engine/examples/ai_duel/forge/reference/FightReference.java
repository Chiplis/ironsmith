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

public class FightReference extends Reference {
    static List<Card> army(Player p,String pattern) {
        var army=new ArrayList<Card>();
        for(char ch:pattern.toCharArray()){
            if(ch=='-')continue;
            if(Character.isDigit(ch))army.add(CurveReference.card(p,ch-'0'));
            else {
                String keyword=switch(ch){case 'D'->"Deathtouch";case 'I'->"Indestructible";case 'T'->"Double strike";default->"Vigilance";};
                String stats=ch=='T'?"2/1":ch=='I'?"2/2":ch=='D'?"1/1":"5/1";
                var d=CardRules.fromScript(List.of("Name:Fighter"+ch,"Types:Creature","ManaCost:"+(ch=='V'?1:2),"PT:"+stats,"K:"+keyword,"Oracle:Test."));
                army.add(Card.fromPaperCard(new PaperCard(d,"TST",CardRarity.Common),p));
            }
        }
        return army;
    }
    static Card spell(Player p, int mode) {
        var d=CardRules.fromScript(List.of("Name:Contest","Types:Sorcery","ManaCost:1",
            "A:SP$ Pump | ValidTgts$ Creature.YouCtrl | AILogic$ "+(mode==2?"PowerDmg":"Fight")+" | SubAbility$ DBFight | SpellDescription$ Contest.",
            "SVar:DBFight:DB$ "+(mode==2?"DealDamage | NumDmg$ 3":"Fight | Defined$ ParentTarget")+" | ValidTgts$ Creature.YouDontCtrl | SpellDescription$ Compete.",
            "Oracle:Contest."));
        return Card.fromPaperCard(new PaperCard(d,"TST",CardRarity.Common),p);
    }
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        profile="Default";
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Fight"));
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
        var groups=List.of("-","1","2","4","5","V","D","I","T","21","15","42","D2","32V","1IV","23DT");
        try(var out=new PrintWriter(args[1])){
            for(int mode:new int[]{0,1,2}){
                var source=spell(p,mode);
                p.getZone(ZoneType.Hand).setCards(List.of(source));
                var sa=source.getFirstSpellAbility();
                sa.setActivatingPlayer(p);
                for(String a:groups)for(String b:groups){
                    var mine=army(p,a);
                    var theirs=army(q,b);
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    q.getZone(ZoneType.Battlefield).setCards(theirs);
                    for(int seed:new int[]{0,7,12}){
                        sa.resetTargets();
                        sa.getSubAbility().resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        int bonus=mode==1?1:0;
                        boolean play=forge.ai.ability.FightAi.canFight(p,sa,bonus,bonus).willingToPlay();
                        out.printf("%d %s %s %d %d %d%n",mode,a,b,seed,
                            play?mine.indexOf(sa.getTargets().getFirstTargetedCard()):-1,
                            play?theirs.indexOf(sa.getSubAbility().getTargets().getFirstTargetedCard()):-1);
                    }
                }
            }
        }
    }
}
