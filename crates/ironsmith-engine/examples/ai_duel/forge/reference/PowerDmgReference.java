// SPDX-License-Identifier: GPL-3.0-or-later
// AILogic$ PowerDmg on Forge card scripts: a pump (PumpAi.pumpTgtAI) or a
// +1/+1 counter (CountersPutAi) followed by damage equal to the creature's
// power (FightAi.canFight), including the two-target Band Together branch.
// Ambuscade is authored with AILogic$ Fight on the same shape as Rabid Gnaw.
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

public class PowerDmgReference extends ControlReference {
    static final List<String> CARDS=List.of("rabid_bite","ambuscade","aggressive_instinct","allies_at_last","felling_blow","rabid_gnaw");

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
        var phases=List.of(PhaseType.MAIN1,PhaseType.MAIN2,PhaseType.END_OF_TURN,PhaseType.COMBAT_BEGIN);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"PowerDmg"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                for(int k=0;k<CARDS.size();k++){
                    String file=CARDS.get(k);
                    var lines=java.nio.file.Files.readAllLines(java.nio.file.Path.of(args[0],"cardsfolder",file.substring(0,1),file+".txt"));
                    var card=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
                    p.getZone(ZoneType.Hand).setCards(List.of(card));
                    var sa=card.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    var sub=sa.getSubAbility();
                    for(int window=0;window<phases.size();window++)
                    for(String a:List.of("-","1","2","3","12","123"))
                    for(String b:List.of("-","2","4","5","24","35","2345"))
                    for(int seed=0;seed<4;seed++){
                        var mine=field(p,a);
                        var theirs=field(q,b);
                        game.getPhaseHandler().devModeSet(phases.get(window),window==2?q:p,false,7);
                        sa.resetTargets();
                        sub.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                        List<Card> own=play?new ArrayList<>(sa.getTargets().getTargetCards()):List.of();
                        var hit=play?sub.getTargets().getFirstTargetedCard():null;
                        out.printf("%d %d %s %s %s %d %d %d %d %d%n",k,window,a,b,mode,seed,play?1:0,
                            own.size()>0?mine.indexOf(own.get(0)):-1,
                            own.size()>1?mine.indexOf(own.get(1)):-1,
                            hit==null?-1:theirs.indexOf(hit));
                    }
                }
            }
        }
    }
}
