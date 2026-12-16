// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.game.ability.AbilityFactory;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class PileReference extends Reference {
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

            var rng=new Random(9047);
            var seats=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(seats,rules,new Match(rules,seats,"Piles"));
            var p=game.getPlayers().get(0);
            var ai=(PlayerControllerAi)p.getController();
            var source=fixture(p,false,1,1,"");
            var best=AbilityFactory.getAbility("SP$ TwoPiles | Defined$ You | Zone$ Graveyard | ValidCards$ Card | Cost$ 0 | SpellDescription$ Probe",source);
            var worst=AbilityFactory.getAbility("SP$ TwoPiles | Defined$ You | Zone$ Graveyard | ValidCards$ Card | Cost$ 0 | AILogic$ Worst | SpellDescription$ Probe",source);
            var multiple=AbilityFactory.getAbility("SP$ MultiplePiles | Defined$ You | Zone$ Graveyard | ValidCards$ Card | Cost$ 0 | SpellDescription$ Probe",source);
            for(var sa:List.of(best,worst,multiple)) sa.setActivatingPlayer(p);
            for(int n=0;n<2048;n++){
                int count=1+n%10;
                out.print(n+" ");
                var cards=new CardCollection();
                var left=new CardCollection();
                var right=new CardCollection();
                int mask=rng.nextInt(1<<count);
                for(int i=0;i<count;i++){
                    int kind=rng.nextInt(n%3==0?6:10);
                    var card=fixture(p,kind==9,kind+1,kind+1,kind==2?"Flying":"");
                    if(kind>=6 && kind!=9)card.setType(CardType.parse(kind==7?"Sorcery":"Artifact",false));
                    card.setManaCost(forge.card.mana.ManaCost.get(new int[]{1,2,3,4,3,1,2,4,8,0}[kind]));
                    cards.add(card);
                    ((mask&(1<<i))!=0?left:right).add(card);
                    out.print(kind);
                }
                p.getZone(ZoneType.Graveyard).setCards(cards);
                out.print(" "+mask);
                for(var sa:List.of(best,multiple)){
                    var split=ai.chooseCardsForEffect(cards,sa,"",0,count,false,null);
                    out.print(" ");
                    for(var value:split)out.print(cards.indexOf(value));
                }
                for(var sa:List.of(best,worst)){
                    for(var visibility:List.of("False","True","One")){
                        out.print(ai.chooseCardsPile(sa,left,right,visibility)?" 0":" 1");
                    }
                }
                MyRandom.setRandom(new Random(n));
                out.println(SpellApiToAi.Converter.get(best).canPlayWithSubs(p,best).willingToPlay()?" 1":" 0");
            }
        }
    }
}
