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

public class ColorReference extends Reference {
    static Card colored(Player p,int mask) {
        var cost=new StringBuilder();
        for(int i=0;i<5;i++)if((mask & (1<<i))!=0)cost.append("WUBRG".charAt(i)).append(' ');
        if(cost.isEmpty())cost.append('1');
        var rules=CardRules.fromScript(List.of("Name:Card"+mask,"ManaCost:"+cost.toString().trim(),"Types:Creature","PT:1/1","Oracle:Unit."));
        return Card.fromPaperCard(new PaperCard(rules,"TST",CardRarity.Common),p);
    }
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        profile="Default";
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Colors"));
        var p=game.getPlayers().get(0);
        var q=game.getPlayers().get(1);
        try(var out=new PrintWriter(args[1])){
            for(boolean mana:new boolean[]{false,true}){
                var source=colored(p,0);
                var ability=forge.game.ability.AbilityFactory.getAbility("AB$ "+(mana?"Mana | Produced$ Any":"ChooseColor")+" | Cost$ T | SpellDescription$ Choose.",source);
                ability.setActivatingPlayer(p);
                for(String pattern:List.of("-","0","1","2","3","4","8","16","6,9","12,24","5,25,18","8,8,2,2,4","16,16,4,8","31,18,3,16")){
                    var hand=new ArrayList<Card>();
                    if(!pattern.equals("-"))for(String mask:pattern.split(","))hand.add(colored(p,Integer.parseInt(mask)));
                    p.getZone(ZoneType.Hand).setCards(hand);
                    for(int stack:new int[]{0,2,12,16}){
                        var visible=new ArrayList<Card>();
                        if(stack!=0)visible.add(colored(p,stack));
                        visible.add(colored(q,8));
                        game.getStackZone().setCards(visible);
                        for(int options=1;options<32;options++){
                            byte answer=p.getController().chooseColor("",ability,ColorSet.fromMask(options));
                            out.printf("%d %s %d %d %d%n",mana?1:0,pattern,stack,options,answer);
                        }
                    }
                }
            }
        }
    }
}
