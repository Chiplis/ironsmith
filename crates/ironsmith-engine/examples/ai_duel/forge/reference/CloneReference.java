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

public class CloneReference extends Reference {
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

            var rng=new Random(765);
            for(int i=0;i<528;i++){
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Copies"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                var owned=new ArrayList<Card>();
                var other=new ArrayList<Card>();
                if(i>=512){
                    int state=i-512;
                    var a=TrickReference.creature(p,2,"");
                    var b=TrickReference.creature(p,3,"");
                    a.setName("Hanweir Battlements");
                    b.setName("Hanweir Garrison");
                    if((state&1)!=0)a.setOwner(q);
                    if((state&2)!=0)b.setOwner(q);
                    owned.add(a);
                    if((state&4)!=0)other.add(b);else if((state&8)==0)owned.add(b);
                    p.getZone(ZoneType.Battlefield).setCards(owned);
                    q.getZone(ZoneType.Battlefield).setCards(other);
                    a.setController(p,game.getNextTimestamp());
                    b.setController((state&4)!=0?q:p,game.getNextTimestamp());
                    var sa=forge.game.ability.AbilityFactory.getAbility("AB$ Meld | Cost$ 0 | Primary$ Hanweir Battlements | Secondary$ Hanweir Garrison | Name$ Result | SpellDescription$ Meld.",a);
                    sa.setActivatingPlayer(p);
                    var will=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    out.printf("meld %d %d%n",state,will?1:0);
                    continue;
                }
                var source=TrickReference.creature(p,2,"");
                p.getZone(ZoneType.Hand).setCards(List.of(source));
                var codes=new ArrayList<String>();
                var choices=new ArrayList<Card>();
                for(int j=0;j<=i%6;j++){
                    int code=rng.nextInt(24);
                    int size=1+code%6;
                    var controller=code<12?p:q;
                    boolean legend=code%12>=6;
                    var card=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                        "Name:Unit "+j,"ManaCost:3","Types:"+(legend?"Legendary ":"")+"Creature",
                        "PT:"+size+"/"+size,"Oracle:Unit.")),"TST",CardRarity.Common),controller);
                    (controller==p?owned:other).add(card);
                    choices.add(card);
                    codes.add(Integer.toString(code));
                }
                p.getZone(ZoneType.Battlefield).setCards(owned);
                q.getZone(ZoneType.Battlefield).setCards(other);
                for(int nonlegend=0;nonlegend<2;nonlegend++){
                    var sa=forge.game.ability.AbilityFactory.getAbility("DB$ Clone | Choices$ Creature.Other"
                        +(nonlegend==1?" | NonLegendary$ True":"")+" | SpellDescription$ Copy.",source);
                    sa.setActivatingPlayer(p);
                    var answer=SpellApiToAi.Converter.get(sa).chooseSingleEntity(p,sa,choices,true,p,Map.of());
                    out.printf("clone %d %d %s%n",nonlegend,choices.indexOf(answer),String.join(" ", codes));
                }
            }
        }
    }
}
