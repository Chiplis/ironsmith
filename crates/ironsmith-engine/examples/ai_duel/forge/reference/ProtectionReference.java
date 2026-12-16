// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.CardType;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.util.*;
import java.io.PrintWriter;
import java.util.List;

public class ProtectionReference extends Reference {
    public static void main(String[] args)throws Exception {
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String color:List.of("W","U","B","R","G")) for(int seat=0;seat<2;seat++) for(int target=0;target<7;target++){
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Protection"));
                var p=game.getPlayers().get(0);
                var caster=game.getPlayers().get(seat);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,5);
                var card=fixture(caster,false,0,0,"");
                card.setType(CardType.parse("Instant",false));
                card.setName("Threat");
                card.setColor(color);
                String action=target==0?"Draw | NumCards$ 1":target<=2?"DealDamage | ValidTgts$ Player | NumDmg$ 1":
                    target<=4?"Destroy | ValidTgts$ Creature":"Counter | TargetType$ Spell | ValidTgts$ Card";
                var sa=AbilityFactory.getAbility("SP$ "+action+" | Cost$ "+color+" | SpellDescription$ Test",card);
                sa.setActivatingPlayer(caster);
                if(target>0){
                    var victim=game.getPlayers().get((target-1)%2);
                    if(target<=2)sa.getTargets().add(victim);
                    else if(target<=4){
                        var creature=fixture(victim,false,2,2,"");
                        victim.getZone(ZoneType.Battlefield).setCards(List.of(creature));
                        sa.getTargets().add(creature);
                    }else{
                        var initial=fixture(victim,false,0,0,"");
                        initial.setType(CardType.parse("Instant",false));
                        var draw=AbilityFactory.getAbility("SP$ Draw | NumCards$ 2 | Cost$ 2 | SpellDescription$ Draw",initial);
                        draw.setActivatingPlayer(victim);
                        game.getStack().add(draw);
                        sa.getTargets().add(game.getStack().peekAbility());
                    }
                }
                game.getStack().add(sa);
                out.printf("%s %d %d %b%n",color,seat,target,SpecialCardAi.VeilOfSummer.consider(p,null));
            }
        }
    }
}
