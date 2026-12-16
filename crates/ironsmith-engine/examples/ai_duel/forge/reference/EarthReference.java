// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.game.ability.AbilityFactory;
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

public class EarthReference extends Reference {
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

            var rng=new Random(976);
            var seats=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(seats,rules,new Match(rules,seats,"Lands"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            var host=fixture(p,false,0,0,"");
            host.setType(CardType.parse("Sorcery",false));
            p.getZone(ZoneType.Hand).setCards(List.of(host));
            for(int n=0;n<1536;n++){
                var lands=new ArrayList<Card>();
                var auras=new ArrayList<Card>();
                game.getPhaseHandler().devModeSet(n%2==0?PhaseType.MAIN1:PhaseType.MAIN2,p,false,4);
                var sa=AbilityFactory.getAbility("SP$ Earthbend | Num$ 3 | ValidTgts$ Land.YouCtrl | Cost$ 1 | SpellDescription$ Probe",host);
                sa.setActivatingPlayer(p);
                MyRandom.setRandom(new Random(n));
                int count=n%9;
                out.print(n);
                for(int k=0;k<count;k++){
                    int kind=rng.nextInt(6);
                    var land=fixture(p,true,0,0,"");
                    land.setName(List.of("Forest","Island","Coast","Hills","Grove","Delta").get(kind));
                    if(kind==1)land.setType(CardType.parse("Basic Land Island",false));
                    if(kind>=2)land.setType(CardType.parse(kind==3?"Land Creature":"Land",false));
                    if(kind>=4){
                        var ability=AbilityFactory.getAbility("AB$ Draw | Cost$ "+(kind==4?"T ":"")+"Sac<1/CARDNAME> | NumCards$ 1 | SpellDescription$ Draw a card.",land);
                        land.addSpellAbility(ability);
                    }
                    land.setTapped(rng.nextBoolean());
                    lands.add(land);
                    out.print(" "+kind+(land.isTapped()?1:0));
                }
                p.getZone(ZoneType.Battlefield).setCards(lands);
                for(var land:lands){
                    int num=rng.nextInt(4)==0?1+rng.nextInt(2):0;
                    out.print(" "+num);
                    for(int i=0;i<num;i++){
                        var aura=fixture(q,false,0,0,"");
                        aura.setType(CardType.parse("Enchantment Aura",false));
                        aura.attachToEntity(land,sa,true);
                        auras.add(aura);
                    }
                    if(land.getEnchantedBy().size()!=num)throw new AssertionError(num);
                }
                q.getZone(ZoneType.Battlefield).setCards(auras);
                var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                out.println(" "+(decision.willingToPlay()?lands.indexOf(sa.getTargets().getFirstTargetedCard()):-1));
            }
        }
    }
}
