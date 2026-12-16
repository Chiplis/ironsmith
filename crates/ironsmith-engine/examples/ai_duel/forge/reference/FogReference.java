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

public class FogReference extends Reference {
    public static void main(String[] args)throws Exception{
        check(args,1);
    }
    static void check(String[] args,int lands)throws Exception{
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
            var cardRules=CardRules.fromScript(List.of("Name:Cloud","ManaCost:G","Types:Instant","A:SP$ Fog | SpellDescription$ Prevent all combat damage that would be dealt this turn.","Oracle:Prevent all combat damage that would be dealt this turn."));
            var paper=new PaperCard(cardRules,"TST",CardRarity.Common);
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                for(int copies:new int[]{1,2,3})for(int life:new int[]{3,6,10,20})
                for(int n:new int[]{1,2,3,4,5,7,10,18,20})for(int side=0;side<4;side++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Fog"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    boolean own=side==3;
                    var me=own?q:p;
                    var them=own?p:q;
                    var ph=game.getPhaseHandler();
                    ph.devModeSet(PhaseType.MAIN1,them,false,7);
                    p.setLife(life,null);
                    var list=new ArrayList<Card>();
                    for(int i=0;i<copies;i++)list.add(Card.fromPaperCard(paper,p));
                    p.getZone(ZoneType.Hand).setCards(list);
                    var fog=list.get(0);
                    var sa=fog.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.Fog).findFirst().get();
                    for(var c:list)for(var a:c.getSpellAbilities())a.setActivatingPlayer(p);
                    var attacker=fixture(them,false,n,n,side==2?"Trample":"");
                    var blocker=fixture(me,false,2,2,"");
                    var forest=LandReference.land(p,4);
                    p.getZone(ZoneType.Battlefield).setCards(own?List.of(forest,attacker):side==0?List.of(forest):List.of(forest,blocker));
                    q.getZone(ZoneType.Battlefield).setCards(own?List.of():List.of(attacker));
                    attacker.setSickness(false);
                    for(int i=1;i<lands;i++) p.getZone(ZoneType.Battlefield).add(LandReference.land(p,4));
                    var ai=SpellApiToAi.Converter.get(sa);
                    MyRandom.setRandom(new Random(7));
                    if(ai.canPlayWithSubs(p,sa).willingToPlay()) throw new AssertionError("early");
                    boolean held=!AiCardMemory.isMemorySetEmpty(p,AiCardMemory.MemorySet.HELD_MANA_SOURCES_FOR_ENEMY_DECLBLK);
                    boolean saved=AiCardMemory.isRememberedCard(p,fog,AiCardMemory.MemorySet.CHOSEN_FOG_EFFECT);
                    ph.devModeSet(PhaseType.COMBAT_DECLARE_BLOCKERS,them,false,7);
                    var combat=new Combat(them);
                    ph.setCombat(combat);
                    combat.addAttacker(attacker,me);
                    if(side==1||side==2){
                        combat.addBlocker(attacker,blocker);
                        combat.setBlocked(attacker,true);
                    }
                    for(int seed:new int[]{7,4096}){
                        MyRandom.setRandom(new Random(seed));
                        var decision=ai.canPlayWithSubs(p,sa);
                        out.printf("%s %d %d %d %d %d %d %d %d%n",mode,copies,life,n,side,seed,held?1:0,saved?1:0,decision.willingToPlay()?1:0);
                    }
                }
            }
        }
    }
}
