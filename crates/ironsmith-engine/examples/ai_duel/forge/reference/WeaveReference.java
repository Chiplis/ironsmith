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

public class WeaveReference extends Reference {
    static Card aura(Player p,int cost,String key,String filter){
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
            "Name:Cloth"+key,"ManaCost:"+cost,"Types:Enchantment Aura","K:Enchant:"+filter,
            "K:Aura swap:1","Oracle:Aura swap.")),"TST",CardRarity.Common),p);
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

            profile="Default";
            for(int cost=1;cost<=5;cost++)for(int setup=0;setup<4;setup++)
            for(int a=0;a<=5;a++)for(int b=0;b<=5;b++)for(int restricted=0;restricted<2;restricted++){
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Weave"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                var owner=(setup&1)==0?p:q;
                var wearer=TrickReference.creature(owner,3,"");
                var cloth=aura((setup&2)==0?p:q,cost,"S","Creature");
                var field=new ArrayList<Card>();
                field.add(cloth);
                field.add(LandReference.land(p,4));
                if(owner==p)field.add(wearer);else q.getZone(ZoneType.Battlefield).setCards(List.of(wearer));
                p.getZone(ZoneType.Battlefield).setCards(field);
                var sa=cloth.getSpellAbilities().stream().filter(x->x.getApi()==forge.game.ability.ApiType.ExchangeZone).findFirst().orElseThrow();
                sa.setActivatingPlayer(p);
                cloth.attachToEntity(wearer,sa,true);
                var hand=new forge.game.card.CardCollection();
                var first=aura(p,Math.max(1,a),"A","Creature");
                var second=aura(p,Math.max(1,b),"B",restricted==1?"Creature.YouCtrl":"Creature");
                if(a>0)hand.add(first);
                if(b>0)hand.add(second);
                p.getZone(ZoneType.Hand).setCards(hand);
                MyRandom.setRandom(new Random(7));
                var handler=SpellApiToAi.Converter.get(sa);
                boolean will=handler.canPlayWithSubs(p,sa).willingToPlay();
                var choice=will?p.getController().chooseSingleEntityForEffect(hand,sa,"",true,null):null;
                out.printf("%d %d %d %d %d %d %d %d%n",cost,setup,a,b,restricted,will?1:0,choice==first?1:choice==second?2:0,MyRandom.getRandom().nextInt(100));
            }
        }
    }
}
