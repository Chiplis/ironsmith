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

public class EvasionReference extends Reference {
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

            var spell=new PaperCard(CardRules.fromScript(List.of("Name:Wings","ManaCost:1","Types:Sorcery",
                "A:SP$ Pump | KW$ Flying | ValidTgts$ Creature | Cost$ 1 | SpellDescription$ Wings.","Oracle:Wings.")),"TST",CardRarity.Common);
            for(String mode:List.of("Default","Reckless","Cautious","Experimental")){
                profile=mode;
                for(int power=1;power<=5;power++)for(int size=0;size<=6;size++)
                for(int life:new int[]{4,20})for(int seed:new int[]{0,7,42,4096}){
                    var players=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(players,rules,new Match(rules,players,"Evasion"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                    if(life!=20)q.setLife(life,null);
                    var a=TrickReference.creature(p,power,"");
                    a.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(List.of(a));
                    if(size>0){
                        var b=TrickReference.creature(q,size,"");
                        b.setSickness(false);
                        q.getZone(ZoneType.Battlefield).setCards(List.of(b));
                    }
                    var card=Card.fromPaperCard(spell,p);
                    p.getZone(ZoneType.Hand).setCards(List.of(card));
                    var sa=card.getSpellAbilities().get(0);
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    out.printf("%s %d %d %d %d %d %d%n",mode,power,size,life,seed,
                        result.willingToPlay()?1:0,MyRandom.getRandom().nextInt(100));
                }
            }
        }
    }
}
