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

public class BalanceReference extends Reference {
    static void board(Player p,int code,Card spell) {
        var cards=new ArrayList<Card>();
        for(int i=0;i<code%6;i++)cards.add(LandReference.land(p,4));
        for(int i=0;i<(code/6)%6;i++)cards.add(fixture(p,false,2,2,""));
        for(int i=0;i<(code/36)%3;i++){
            var rock=fixture(p,false,0,0,"");
            rock.setType(CardType.parse("Artifact",false));
            cards.add(rock);
        }
        p.getZone(ZoneType.Battlefield).setCards(cards);
        cards.clear();
        if(spell!=null)cards.add(spell);
        for(int i=0;i<code/108;i++)cards.add(fixture(p,false,1,1,""));
        p.getZone(ZoneType.Hand).setCards(cards);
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

            var cases=new Random(25);
            for(int seats=2;seats<=4;seats++)for(int i=0;i<320;i++){
                var entries=List.of(registered("A"),registered("B"),registered("C"),registered("D")).subList(0,seats);
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Equality"));
                var players=game.getPlayers();
                var p=players.get(0);
                var source=fixture(p,false,0,0,"");
                source.setType(CardType.parse("Sorcery",false));
                source.setManaCost(forge.card.mana.ManaCost.get(2));
                var codes=new ArrayList<String>();
                for(int j=0;j<seats;j++){
                    int code=cases.nextInt(108*8);
                    codes.add(String.valueOf(code));
                    board(players.get(j),code,j==0?source:null);
                }
                players.get(seats-1).setLife(9,null);
                game.getPhaseHandler().devModeSet(i%2==0?PhaseType.MAIN1:PhaseType.MAIN2,p,false,8);
                for(int all=0;all<2;all++){
                    var ability=forge.game.ability.AbilityFactory.getAbility("SP$ Balance | Cost$ 2 | Valid$ "+
                        (all==1?"Permanent | AILogic$ BalancePermanents":"Land | AILogic$ BalanceCreaturesAndLands")+
                        " | SpellDescription$ Equalize.",source);
                    ability.setActivatingPlayer(p);
                    int seed=cases.nextInt(1000000);
                    MyRandom.setRandom(new Random(seed));
                    var answer=SpellApiToAi.Converter.get(ability).canPlayWithSubs(p,ability);
                    out.printf("%d %d %d %d %d %s%n",all,1+i%2,seed,answer.willingToPlay()?1:0,
                        MyRandom.getRandom().nextInt(100),String.join(" ",codes));
                }
            }
        }
    }
}
