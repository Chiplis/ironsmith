// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.ai.simulation.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class DuplicateReference extends Reference {
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(int phase:new int[]{1,2}) for(int mana:new int[]{2,3}) {
                for(int a:new int[]{4,8}) for(int b:new int[]{6}) for(boolean haste:new boolean[]{false,true}){
                    MyRandom.setRandom(new Random(7));
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Plan"));
                    var p=game.getPlayers().get(0);
                    game.getPhaseHandler().devModeSet(phase==1?PhaseType.MAIN1:PhaseType.MAIN2,p,false,5);
                    var field=new ArrayList<Card>();
                    for(int i=0;i<mana;i++) field.add(LandReference.land(p,4));
                    var hand=new ArrayList<Card>();
                    hand.add(SearchReference.creature(p,"Alpha",a,haste));
                    hand.add(SearchReference.creature(p,"Beta",b,false));
                    hand.add(SearchReference.creature(p,"Gamma",3,false));
                    hand.add(1,SearchReference.creature(p,"Alpha",a,haste));
                    hand.add(SearchReference.creature(p,"Beta",b,false));
                    var picker=new SpellAbilityPicker(game,p);
                    var line=new StringBuilder();
                    var counts=new StringBuilder();
                    for(int i=0;i<mana;i++){
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        p.getZone(ZoneType.Hand).setCards(hand);
                        counts.append(picker.getCandidateSpellsAndAbilities().size());
                        var sa=picker.chooseSpellAbilityToPlay(null);
                        if(sa==null)break;
                        var chosen=sa.getHostCard();
                        if(!hand.remove(chosen)) throw new AssertionError(chosen);
                        line.append(chosen.getName().charAt(0));
                        if(picker.hasActivePlan())line.append('+');
                        field.get(i).setTapped(true);
                        chosen.setSickness(true);
                        field.add(chosen);
                    }
                    out.printf("%d %d %d %d %b %s %s%n",phase,mana,a,b,haste,line.length()==0?"-":line.toString(),counts.toString());
                }
            }
        }
    }
}

