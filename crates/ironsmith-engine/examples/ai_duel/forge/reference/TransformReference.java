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

public class TransformReference extends Reference {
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

            profile="Default";
            String[] skills={"","Flying","First Strike","Deathtouch","Defender"};
            for(int front:new int[]{1,3,5})for(int back:new int[]{1,2,4,6})for(int keyword=0;keyword<skills.length;keyword++)
            for(int legend=0;legend<6;legend++)for(int blocker:new int[]{0,2,4})for(int stage=0;stage<3;stage++){
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Transform"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var ph=game.getPhaseHandler();
                ph.devModeSet(stage==0?PhaseType.MAIN1:stage==1?PhaseType.COMBAT_DECLARE_BLOCKERS:PhaseType.MAIN2,p,false,6);
                var lines=new ArrayList<>(List.of("Name:Day","ManaCost:3",legend>=4?"Types:Legendary Creature":"Types:Creature","PT:"+front+"/"+front,
                    "A:AB$ SetState | Cost$ 0 | Mode$ Transform | Defined$ Self | SpellDescription$ Transform.",
                    "AlternateMode:DoubleFaced","Oracle:Transform.","ALTERNATE","Name:Night","ManaCost:no cost",
                    legend>0?"Types:Legendary Creature":"Types:Creature","PT:"+back+"/"+back,"Oracle:Night."));
                if(keyword!=0)lines.add("K:"+skills[keyword]);
                var unit=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
                var field=new ArrayList<Card>();
                field.add(unit);
                if(legend>=2){
                    var copy=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of("Name:Night","ManaCost:3",
                        "Types:Legendary Creature","PT:2/2","Oracle:Night.")),"TST",CardRarity.Common),p);
                    field.add(copy);
                }
                p.getZone(ZoneType.Battlefield).setCards(field);
                if(legend==3||legend==5)unit.setCounters(forge.game.card.CounterEnumType.KI,1);
                if(blocker>0){
                    var other=TrickReference.creature(q,blocker,"");
                    q.getZone(ZoneType.Battlefield).setCards(List.of(other));
                    other.setSickness(false);
                }
                unit.setSickness(false);
                if(!unit.hasAlternateState())throw new AssertionError("missing back");
                var sa=unit.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.SetState).findFirst().orElseThrow();
                sa.setActivatingPlayer(p);
                if(stage==1){
                    var combat=new Combat(p);
                    ph.setCombat(combat);
                    combat.addAttacker(unit,q);
                    combat.setBlocked(unit,false);
                }
                MyRandom.setRandom(new Random(7));
                var handler=SpellApiToAi.Converter.get(sa);
                boolean will=handler.canPlayWithSubs(p,sa).willingToPlay();
                boolean confirm=handler.confirmAction(p,sa,null,"",Map.of());
                out.printf("%d %d %d %d %d %d %d %d %d%n",front,back,keyword,legend,blocker,stage,
                    will?1:0,confirm?1:0,MyRandom.getRandom().nextInt(100));
            }
        }
    }
}
