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

public class VatReference extends Reference {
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
            for(int seat=0;seat<2;seat++)for(int prior=0;prior<=5;prior++)
            for(int dead=1;dead<=5;dead++)for(int threat:new int[]{0,1,3,6})
            for(int phase=0;phase<6;phase++){
                if(phase==4 && threat==0)continue;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Imprint"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(new PhaseType[]{PhaseType.MAIN1,PhaseType.MAIN2,PhaseType.MAIN1,PhaseType.COMBAT_BEGIN,PhaseType.COMBAT_DECLARE_ATTACKERS,PhaseType.END_OF_TURN}[phase],phase<2?p:q,false,7);
                var host=fixture(p,false,0,0,"");
                host.setType(CardType.parse("Artifact",false));
                p.getZone(ZoneType.Battlefield).setCards(List.of(host));
                if(threat>0){
                    var guard=CurveReference.card(q,threat);
                    guard.setSickness(false);
                    q.getZone(ZoneType.Battlefield).setCards(List.of(guard));
                    if(phase==4){
                        var combat=new Combat(q);
                        game.getPhaseHandler().setCombat(combat);
                        combat.addAttacker(guard,p);
                    }
                }
                var player=seat==0?p:q;
                if(prior>0) {
                    var card=CurveReference.card(player,prior);
                    player.getZone(ZoneType.Exile).setCards(List.of(card));
                    host.addImprintedCard(card);
                }
                var candidate=CurveReference.card(player,dead);
                player.getZone(ZoneType.Graveyard).setCards(List.of(candidate));
                var sa=forge.game.ability.AbilityFactory.getAbility("DB$ ChangeZone | Origin$ Graveyard | Destination$ Exile | Defined$ Targeted | ValidTgts$ Creature | SpellDescription$ Imprint.",host);
                sa.setActivatingPlayer(p);
                sa.getTargets().add(candidate);
                if(forge.game.ability.AbilityUtils.getDefinedCards(host,"Targeted",sa).getFirst()!=candidate)throw new AssertionError();
                MyRandom.setRandom(new Random(7));
                boolean exile=SpecialCardAi.MimicVat.considerExile(p,sa);
                boolean copy=SpecialCardAi.MimicVat.considerCopy(p,sa).willingToPlay();
                out.printf("%d %d %d %d %d %d %d%n",seat,prior,dead,threat,phase,exile?1:0,copy?1:0);
            }
        }
    }
}
