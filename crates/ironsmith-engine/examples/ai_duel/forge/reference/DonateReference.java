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

public class DonateReference extends Reference {
    static List<Card> board(Player p,String pattern) {
        var cards=new ArrayList<Card>();
        for(char ch:pattern.toCharArray()){
            if(ch=='0'){cards.add(LandReference.land(p,4));continue;}
            var d=CardRules.fromScript(List.of("Name:Gift"+ch,"Types:Enchantment","ManaCost:2","Oracle:Permanent."));
            var card=Card.fromPaperCard(new PaperCard(d,"TST",CardRarity.Common),p);
            int rank=switch(ch){
                case 'I','G','D','B','A'->5;
                case 'S','P','R'->4;
                case 'M','N','V'->3;
                default->0;
            };
            if(rank>0)card.setSVar("DonateMe",String.valueOf(rank));
            cards.add(card);
        }
        return cards;
    }
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        CardType.Constant.BASIC_TYPES.add("Forest");
        profile="Default";
        try(var out=new PrintWriter(args[1])){
            for(int team:new int[]{0,1}) {
                var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D"));
                if(team==1) for(int i=0;i<4;i++) entries.get(i).setTeamNumber(i/2);
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Donate"));
                var players=game.getPlayers();
                for(int me:new int[]{0,2,3}){
                    var p=players.get(me);
                    var source=CurveReference.card(p,3);
                    p.getZone(ZoneType.Hand).setCards(List.of(source));
                    var who=forge.game.ability.AbilityFactory.getAbility("SP$ Pump | Cost$ 2 U | ValidTgts$ Player | SpellDescription$ Choose.",source);
                    var what=forge.game.ability.AbilityFactory.getAbility("SP$ GainControl | Cost$ 2 U | ValidTgts$ Permanent.YouCtrl | SpellDescription$ Give.",source);
                    who.setActivatingPlayer(p);
                    what.setActivatingPlayer(p);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
                    for(String pattern:List.of("00","00X","I","XG","MSI","PS","NI","SM","DI","B","A","M","N","V","R","RGID")){
                        var mine=board(p,pattern);
                        p.getZone(ZoneType.Battlefield).setCards(mine);
                        for(String lands:List.of("000","012","132","431","222"))for(int copies:new int[]{0,1,3,5,7}){
                            for(int i=0,j=0;i<4;i++)if(i!=me){
                                var pl=players.get(i);
                                var their="0".repeat(lands.charAt(j)-'0')+(((copies>>j)&1)==1?pattern.replace("0",""):"");
                                pl.getZone(ZoneType.Battlefield).setCards(board(pl,their));
                                j++;
                            }
                            who.resetTargets();
                            what.resetTargets();
                            boolean play=SpecialCardAi.Donate.considerTargetingOpponent(p,who).willingToPlay();
                            if(play)SpecialCardAi.Donate.considerDonatingPermanent(p,what);
                            out.printf("%d %d %s %s %d %d %d%n",team,me,pattern,lands,copies,
                                play?players.indexOf(who.getTargets().getFirstTargetedPlayer()):-1,
                                play?mine.indexOf(what.getTargets().getFirstTargetedCard()):-1);
                        }
                    }
                    p.getZone(ZoneType.Hand).setCards(List.of());
                }
            }
        }
    }
}
