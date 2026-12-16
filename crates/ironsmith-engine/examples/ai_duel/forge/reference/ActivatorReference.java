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

public class ActivatorReference extends Reference {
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

            var phases=List.of(PhaseType.UPKEEP,PhaseType.MAIN1,PhaseType.COMBAT_BEGIN,PhaseType.COMBAT_DECLARE_ATTACKERS,
                PhaseType.COMBAT_DECLARE_BLOCKERS,PhaseType.MAIN2,PhaseType.END_OF_TURN);
            String[] api={"DealDamage | ValidTgts$ Creature,Player | NumDmg$ 1","Tap | ValidTgts$ Creature"};
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Activated"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var ph=game.getPhaseHandler();
                ph.devModeSet(PhaseType.MAIN1,p,false,7);
                for(int action=0;action<2;action++){
                    var lines=List.of("Name:Host","ManaCost:2","Types:Creature","PT:1/1","Oracle:Probe.",
                        "A:AB$ "+api[action]+" | Cost$ T | SpellDescription$ Use ability.");
                    var source=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
                    var sa=source.getSpellAbilities().stream().filter(a->a.hasParam("ValidTgts")).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    var ally=TrickReference.creature(p,3,"");
                    for(int friends=0;friends<2;friends++){
                        p.getZone(ZoneType.Battlefield).setCards(friends==0?List.of(source):List.of(source,ally));
                        source.setSickness(false);
                        ally.setSickness(false);
                        for(String foes:List.of("-","1","2","5","F","D","C","S","T","12","21","S2","1F","TD","TC5","1CSF")){
                            var army=new ArrayList<Card>();
                            for(char unit:foes.toCharArray()){
                                String ability=switch(unit){case 'F'->"Flying";case 'C'->"Deathtouch";case 'D'->"Defender";default->"";};
                                int size=switch(unit){case 'C'->1;case 'F'->2;case 'S','T','D'->4;default->unit-'0';};
                                if(unit!='-')army.add(TrickReference.creature(q,size,ability));
                            }
                            q.getZone(ZoneType.Battlefield).setCards(army);
                            for(int u=0;u<army.size();u++){
                                army.get(u).setSickness(foes.charAt(u)=='S');
                                army.get(u).setTapped(foes.charAt(u)=='T');
                            }
                            for(int actor=0;actor<2;actor++)for(int phase=0;phase<phases.size();phase++)
                            for(int life:new int[]{1,4,20}){
                                q.setLife(life,null);
                                ph.devModeSet(phases.get(phase),actor==0?p:q,false,7);
                                ph.setCombat(phase>=2&&phase<=4?new Combat(actor==0?p:q):null);
                                sa.resetTargets();
                                MyRandom.setRandom(new Random(7));
                                boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                                int target=play?sa.getTargets().getFirstTargetedPlayer()==q?0:1+army.indexOf(sa.getTargetCard()):-1;
                                out.printf("%s %d %d %s %d %d %d %d %d%n",mode,action,friends,foes,actor,phase,life,target,MyRandom.getRandom().nextInt(100));
                            }
                        }
                    }
                }
            }
        }
    }
}
