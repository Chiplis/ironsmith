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

public class EntranceReference extends Reference {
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

            String[] handlers={
                "DealDamage | NumDmg$ 2 | ValidTgts$ Opponent",
                "DealDamage | NumDmg$ 2 | ValidTgts$ Player",
                "DealDamage | NumDmg$ 2 | ValidTgts$ Creature,Player",
                "DealDamage | NumDmg$ 2 | ValidTgts$ Creature",
                "DealDamage | NumDmg$ 2 | Defined$ You",
                "DealDamage | NumDmg$ 2 | Defined$ Opponent",
                "GainLife | Defined$ You | LifeAmount$ 3",
                "Draw | Defined$ You | NumCards$ 1",
                "Destroy | ValidTgts$ Creature",
                "Destroy | ValidTgts$ Artifact",
                "ChangeZone | Origin$ Battlefield | Destination$ Hand | ValidTgts$ Creature",
                "ChangeZone | Origin$ Battlefield | Destination$ Exile | ValidTgts$ Creature",
                "PutCounter | CounterType$ P1P1 | CounterNum$ 1 | ValidTgts$ Creature",
                "Tap | ValidTgts$ Creature",
                "Pump | NumAtt$ +2 | NumDef$ +2 | ValidTgts$ Creature",
                "LoseLife | Defined$ You | LifeAmount$ 2",
                "Discard | Defined$ You | NumCards$ 1 | Mode$ TgtChoose",
                "Draw | Defined$ You | NumCards$ 3",
                "GainLife | Defined$ Opponent | LifeAmount$ 3"
            };
            profile="Default";
            for(int k=0;k<handlers.length;k++)for(int life:new int[]{2,4,5,6,7,20})for(int other:new int[]{0,1,2,4})
            for(int own:new int[]{0,3})for(int library:new int[]{1,4,5,6,7,12})for(int opt=0;opt<2;opt++){
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Entrance"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var ai=((PlayerControllerAi)p.getController()).getAi();
                game.setAge(GameStage.Play);
                p.setLife(life,null);
                q.setLife(life,null);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,6);
                var unit=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of("Name:Scout","ManaCost:3","Types:Creature","PT:2/2",
                    "T:Mode$ ChangesZone | Origin$ Any | Destination$ Battlefield | ValidCard$ Card.Self | Execute$ Enter | "+
                    (opt==1?"OptionalDecider$ You | ":"")+"TriggerDescription$ Enter.","SVar:Enter:DB$ "+handlers[k],"Oracle:Enter.")),"TST",CardRarity.Common),p);
                p.getZone(ZoneType.Hand).setCards(List.of(unit));
                var lib=new ArrayList<Card>();
                for(int i=0;i<library;i++)lib.add(LandReference.land(p,4));
                p.getZone(ZoneType.Library).setCards(lib);
                if(own>0){
                    var c=TrickReference.creature(p,own,"");
                    p.getZone(ZoneType.Battlefield).setCards(List.of(c));
                    c.setSickness(false);
                }
                if(other>0){
                    var c=TrickReference.creature(q,other,"");
                    q.getZone(ZoneType.Battlefield).setCards(List.of(c));
                    c.setSickness(false);
                }
                var sa=unit.getFirstSpellAbility();
                sa.setActivatingPlayer(p);
                MyRandom.setRandom(new Random(7));
                boolean ok=ai.checkETBEffects(unit,sa,null);
                out.printf("%d %d %d %d %d %d %d %d%n",k,life,other,own,library,opt,ok?1:0,MyRandom.getRandom().nextInt(100));
            }
        }
    }
}
