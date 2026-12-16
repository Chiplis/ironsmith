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

public class CharmReference extends Reference {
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
            String[] types={"Creature","Artifact","Enchantment"};
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                for(int friendly=0;friendly<8;friendly++)for(int enemy=0;enemy<8;enemy++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Charm"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,7);
                    var source=fixture(p,false,0,0,"");
                    source.setName("Decision");
                    source.setType(CardType.parse("Sorcery",false));
                    source.setManaCost(forge.card.mana.ManaCost.get(1));
                    var mine=new ArrayList<Card>();
                    var theirs=new ArrayList<Card>();
                    for(int i=0;i<3;i++){
                        source.setSVar("DB"+i,"DB$ Destroy | ValidTgts$ "+types[i]+" | SpellDescription$ Destroy target "+types[i]+".");
                        for(var owner:List.of(p,q)){
                            if(((owner==p?friendly:enemy)&(1<<i))==0)continue;
                            var permanent=fixture(owner,false,7,7,"");
                            permanent.setType(CardType.parse(types[i],false));
                            permanent.setManaCost(forge.card.mana.ManaCost.get(8));
                            (owner==p?mine:theirs).add(permanent);
                        }
                    }
                    p.getZone(ZoneType.Hand).setCards(List.of(source));
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    q.getZone(ZoneType.Battlefield).setCards(theirs);
                    for(int n=1;n<=3;n++){
                        var sa=forge.game.ability.AbilityFactory.getAbility("SP$ Charm | Choices$ DB0,DB1,DB2 | CharmNum$ "+n+" | Cost$ 1 | SpellDescription$ Choose",source);
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(7));
                        for(var sub:sa.getAdditionalAbilityList("Choices"))sub.setActivatingPlayer(p);
                        var answer=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        int mask=0;
                        if(answer.willingToPlay()){
                            for(var sub:sa.getChosenList()){
                                int i=List.of(types).indexOf(sub.getParam("ValidTgts"));
                                if(i<0 || sub.getTargets().getFirstTargetedCard().getController()!=q) throw new AssertionError(sub);
                                mask|=1<<i;
                            }
                            if(Integer.bitCount(mask)!=n || (mask&enemy)!=mask)throw new AssertionError(mask);
                        }
                        // CharmAi uses Collections.shuffle independently of MyRandom.
                        // Preserve the permissible set instead of an unstable tie.
                        out.printf("%s %d %d %d %d%n",mode,friendly,enemy,n,mask==0?0:enemy);
                    }
                }
            }
        }
    }
}
