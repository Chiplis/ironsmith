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

public class SiphonReference extends Reference {
    public static void main(String[] args)throws Exception{
        check(args, true, new String[]{
                "ActivateAbility | ValidTgts$ Player | Type$ Land | ManaAbility$ True | SubAbility$ Drain",
                "DrainMana | ValidTgts$ Player",
                "DrainMana | Defined$ You",
                "DrainMana | Defined$ Opponent"
            });
    }
    static void check(String[] args, boolean useLands, String[] effects)throws Exception{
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

            profile="Default";
            for(int team=0;team<3;team++){
                int n=team==2?2:4;
                var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D")).subList(0,n);
                if(team==1)for(int i=0;i<n;i++)entries.get(i).setTeamNumber(i/2);
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Siphon"));
                game.setAge(GameStage.Play);
                var players=game.getPlayers();
                for(int who=0;who<n;who++){
                    var p=players.get(who);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                    for(int board=0;board<(1<<n);board++){
                        for(int i=0;i<n;i++){
                            var q=players.get(i);
                            var permanents=new ArrayList<Card>();
                            if((board&(1<<i))!=0){
                                var unit=useLands ? LandReference.land(q,4)
                                    : Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                                      "Name:Unit","ManaCost:3","Types:Creature","PT:3/3","Oracle:")),"TST",CardRarity.Common),q);
                                unit.setTapped(i%2==0);
                                permanents.add(unit);
                            }
                            q.getZone(ZoneType.Battlefield).setCards(permanents);
                        }
                        for(int health=0;health<5;health++)for(int k=0;k<effects.length;k++){
                            for(int i=0;i<n;i++)players.get(i).setLife(health==4?20:5+5*((health+i)%4),null);
                            var card=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of("Name:Pool","ManaCost:2","Types:Sorcery",
                                "A:SP$ "+effects[k]+" | Cost$ 2 | SpellDescription$ Mana.","SVar:Drain:DB$ DrainMana | Defined$ Targeted | DrainMana$ True","Oracle:Mana.")),"TST",CardRarity.Common),p);
                            p.getZone(ZoneType.Hand).setCards(List.of(card));
                            var sa=card.getFirstSpellAbility();sa.setActivatingPlayer(p);
                            MyRandom.setRandom(new Random(7));
                            boolean cast=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                            int chosen=sa.getTargets().isEmpty()?-1:players.indexOf(sa.getTargets().getFirstTargetedPlayer());
                            out.printf("%d %d %d %d %d %d %d %d%n",team,who,board,health,k,cast?1:0,chosen,MyRandom.getRandom().nextInt(100));
                        }
                    }
                }
            }
        }
    }
}
