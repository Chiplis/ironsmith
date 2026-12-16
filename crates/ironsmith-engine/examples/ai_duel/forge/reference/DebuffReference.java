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

public class DebuffReference extends Reference {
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

            String[] keys={"Flying","First Strike","Trample","Vigilance"};
            var rng=new Random(63);
            for(int i=0;i<704;i++){
                var entries=new ArrayList<forge.game.player.RegisteredPlayer>();
                int n=2+i%3;
                for(int j=0;j<n;j++)entries.add(registered("Seat"+j));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Debuff"));
                var players=game.getPlayers();
                var p=players.get(0);
                int actor=i/3%2;
                int step=i/6%4;
                var phase=game.getPhaseHandler();
                phase.devModeSet(List.of(PhaseType.MAIN1,PhaseType.COMBAT_DECLARE_ATTACKERS,
                    PhaseType.COMBAT_DECLARE_BLOCKERS,PhaseType.MAIN2).get(step),players.get(actor),false,6);
                if(step==1||step==2)phase.setCombat(new Combat(players.get(actor)));
                int ability=i/24%4;
                var text="SP$ Debuff | Cost$ 1 | ValidTgts$ Creature | Keywords$ "+keys[ability]+" | SpellDescription$ Debuff.";
                var paper=new PaperCard(CardRules.fromScript(List.of("Name:Test","ManaCost:1","Types:Instant","A:"+text,"Oracle:Debuff.")),"TST",CardRarity.Common);
                var card=Card.fromPaperCard(paper,p);
                p.getZone(ZoneType.Hand).setCards(List.of(card));
                var all=new ArrayList<Card>();
                var codes=new ArrayList<String>();
                for(int j=0;j<n;j++){
                    var owner=players.get(j);
                    if(j==1&&i%5==0)owner.setLife(7,null);
                    var field=new ArrayList<Card>();
                    for(int k=0;k<3;k++){
                        int key=k==0&&i%4!=0?ability:rng.nextInt(4);
                        int size=rng.nextInt(5)+1;
                        field.add(TrickReference.creature(owner,size,keys[key]));
                        codes.add(Integer.toString(5*key+size-1));
                    }
                    owner.getZone(ZoneType.Battlefield).setCards(field);
                    all.addAll(field);
                }
                var sa=card.getFirstSpellAbility();
                sa.setActivatingPlayer(p);
                MyRandom.setRandom(new Random(7+i));
                var answer=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                out.printf("%d %d %d %d %d %d %d %s%n",i,n,actor,step,ability,answer.willingToPlay()?
                    all.indexOf(sa.getTargets().getFirstTargetedCard()):-1,MyRandom.getRandom().nextInt(100),String.join(" ",codes));
            }
        }
    }
}
