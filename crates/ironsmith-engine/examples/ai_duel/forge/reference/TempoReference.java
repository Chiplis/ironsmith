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

public class TempoReference extends Reference {
    static Card card(Player p,int type) {
        if(type<6)return CurveReference.card(p,type);
        int cost=type==6?1:2;
        String effect=type==6?"DealDamage | ValidTgts$ Creature,Player | NumDmg$ 2":"Destroy | ValidTgts$ Creature";
        var lines=List.of("Name:Action"+type,"ManaCost:"+cost,"Types:Sorcery",
            "A:SP$ "+effect+" | Cost$ "+cost+" | SpellDescription$ Removal.","Oracle:Removal.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        try(var out=new PrintWriter(args[1])){
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                for(String deck:List.of("0012465001705","0005376011204","0026677003011","0116334000570")){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Curve"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var threats=new ArrayList<Card>();
                    int[] sizes={1,3,2,4,5,2,6};
                    var ai=((PlayerControllerAi)p.getController()).getAi();
                    var hand=new ArrayList<Card>();
                    var field=new ArrayList<Card>();
                    for(int i=0;i<6;i++) hand.add(card(p,deck.charAt(i)-'0'));
                    MyRandom.setRandom(new Random(7));
                    for(int turn=1;turn<=7;turn++){
                        p.resetLandsPlayedThisTurn();
                        if(turn>1){
                            var unit=SearchReference.creature(q,"Unit"+turn,sizes[turn-1],false);
                            unit.setSickness(false);
                            threats.add(unit);
                        }
                        for(var t:threats)t.setDamage(0);
                        hand.add(card(p,deck.charAt(turn+5)-'0'));
                        for(var c:field) { c.setTapped(false); c.setSickness(false); }
                        for(int phase:new int[]{1,2}){
                            game.getPhaseHandler().devModeSet(phase==1?PhaseType.MAIN1:PhaseType.MAIN2,p,false,2*turn-1);
                            var line=new StringBuilder();
                            for(int n=0;n<16;n++){
                                p.getZone(ZoneType.Hand).setCards(hand);
                                p.getZone(ZoneType.Battlefield).setCards(field);
                                q.getZone(ZoneType.Battlefield).setCards(threats);
                                var choice=ai.chooseSpellAbilityToPlay();
                                if(choice==null||choice.isEmpty()) break;
                                var c=choice.get(0).getHostCard();
                                if(!hand.remove(c)) throw new AssertionError(c);
                                if(c.isLand()) p.addLandPlayedThisTurn();
                                else {
                                    int cost=c.getCMC();
                                    for(var l:field) if(l.isLand()&&!l.isTapped()&&cost>0){
                                        l.setTapped(true); cost--;
                                    }
                                    if(cost!=0) throw new AssertionError("unpayable "+c);
                                }
                                if(c.isSorcery()){
                                    var victim=choice.get(0).getTargets().getTargetEntities().iterator().next();
                                    line.append(c.getName().charAt(6));
                                    if(victim instanceof Card target){
                                        line.append((char)('A'+threats.indexOf(target)));
                                        if(!threats.contains(target))throw new AssertionError(target);
                                        if(c.getCMC()==1)target.setDamage(target.getDamage()+2);
                                        if(c.getCMC()==2 || target.getDamage()>=target.getNetToughness())threats.remove(target);
                                    }else if(victim==q){
                                        line.append('P');
                                        q.setLife(q.getLife()-2,null);
                                    }else throw new AssertionError(victim);
                                    continue;
                                }
                                line.append(c.getCMC());
                                c.setSickness(true);
                                field.add(c);
                            }
                            out.printf("%s %s %d %d %s%n",name,deck,turn,phase,line.length()==0?"-":line.toString());
                        }
                    }
                }
            }
        }
    }
}
