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

public class SourceReference extends Reference {
    static class Probe extends forge.ai.ability.ChooseSourceAi {
        boolean willing(Player p,forge.game.spellability.SpellAbility sa){
            return checkApiLogic(p,sa).willingToPlay();
        }
    }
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

            var brain=new Probe();
            for(int phase=0;phase<2;phase++)for(int mask=0;mask<8;mask++)
            for(int variant=0;variant<6;variant++)for(int stack=0;stack<8;stack++){
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Prevention"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var ph=game.getPhaseHandler();
                ph.devModeSet(phase==0?PhaseType.COMBAT_DECLARE_ATTACKERS:PhaseType.COMBAT_DECLARE_BLOCKERS,q,false,5);
                var combat=new Combat(q);
                ph.setCombat(combat);
                var board=new ArrayList<Card>();
                var guards=new ArrayList<Card>();
                for(int j=0;j<3;j++){
                    var a=fixture(q,false,j+1,4-j,variant==j?"Flying":variant==3+j?"Double strike":"");
                    var b=fixture(p,false,1,1,"");
                    a.setSickness(false);
                    board.add(a);
                    guards.add(b);
                }
                p.getZone(ZoneType.Battlefield).setCards(guards);
                q.getZone(ZoneType.Battlefield).setCards(board);
                for(int j=0;j<3;j++){
                    combat.addAttacker(board.get(j),p);
                    if((mask & (1<<j))!=0)combat.addBlocker(board.get(j),guards.get(j));
                    combat.setBlocked(board.get(j),(mask & (1<<j))!=0);
                }
                var choices=new ArrayList<Card>(board);
                MyRandom.setRandom(new Random(7));
                for(int k=0;k<2;k++)if(k==0?stack>=4:stack%4!=0){
                    var card=fixture(q,false,0,0,"");
                    card.setType(CardType.parse("Instant",false));
                    var effect=forge.game.ability.AbilityFactory.getAbility("SP$ DealDamage | NumDmg$ 2 | ValidTgts$ Player | Cost$ 1 | "+(k==1&&stack%4==3?"NoPrevention$ True | ":"")+"SpellDescription$ Probe.",card);
                    effect.setActivatingPlayer(q);
                    effect.getTargets().add(k==1&&stack%4==2?q:p);
                    game.getStack().add(effect);
                    choices.add(game.getStack().peekAbility().getHostCard());
                }
                var host=fixture(p,false,0,0,"");
                host.setType(CardType.parse("Instant",false));
                var spell=forge.game.ability.AbilityFactory.getAbility("SP$ ChooseSource | Choices$ Card,Emblem | AILogic$ NeedsPrevention | Cost$ W | SpellDescription$ Save.",host);
                spell.setActivatingPlayer(p);
                boolean willing=brain.willing(p,spell);
                var source=brain.chooseSingleCard(p,spell,choices,false,p,Map.of());
                out.printf("%d %d %d %d %d %d%n",phase,mask,variant,stack,willing?1:0,choices.indexOf(source));
            }
        }
    }
}
