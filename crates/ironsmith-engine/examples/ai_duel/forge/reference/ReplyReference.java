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

public class ReplyReference extends Reference {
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

            for(String mode:List.of("Default","Reckless","Cautious","Experimental")){
                profile=mode;
                for(int seat=0;seat<2;seat++)for(int cost:new int[]{1,2,4,6})
                for(int copy=0;copy<2;copy++)for(int ping=0;ping<2;ping++)
                for(int life:new int[]{1,5,6,20})for(int kind=0;kind<2;kind++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Reply"));
                    game.setAge(GameStage.Play);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var caster=seat==0?p:q;
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN2,caster,false,8);
                    p.getZone(ZoneType.Library).setCards(StrategyReference.creatures(p,20));
                    q.getZone(ZoneType.Library).setCards(StrategyReference.creatures(q,20));
                    q.setLife(life,null);
                    var field=new ArrayList<Card>();
                    for(int i=0;i<2;i++)field.add(LandReference.land(p,4));
                    var unit=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of("Name:Source","ManaCost:3","Types:Creature","PT:1/1","A:AB$ DealDamage | Cost$ T | NumDmg$ 1 | ValidTgts$ Creature,Player | SpellDescription$ Damage.","Oracle:Damage.")),"TST",CardRarity.Common),p);
                    if(ping==1)field.add(unit);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    unit.setSickness(false);
                    if(copy==1)p.getZone(ZoneType.Hand).setCards(List.of(CopyReference.spell(p,"Reply",2,5)));
                    var top=CopyReference.spell(caster,"Spell",cost,kind).getFirstSpellAbility();
                    top.setActivatingPlayer(caster);
                    game.getStack().add(top);
                    if(game.getStack().isEmpty())throw new AssertionError();
                    MyRandom.setRandom(new Random(7));
                    var plays=((PlayerControllerAi)p.getController()).getAi().chooseSpellAbilityToPlay();
                    String chosen=plays==null?"pass":plays.getFirst().getApi().name();
                    out.printf("%s %d %d %d %d %d %d %s %d%n",profile,seat,cost,copy,ping,life,kind,chosen,MyRandom.getRandom().nextInt(100));
                }
            }
        }
    }
}
