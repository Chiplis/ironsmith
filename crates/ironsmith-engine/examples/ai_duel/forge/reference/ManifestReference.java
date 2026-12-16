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

public class ManifestReference extends Reference {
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

            var cases=new Random(32);
            var phases=new PhaseType[]{PhaseType.MAIN1,PhaseType.MAIN2,PhaseType.MAIN1,
                PhaseType.COMBAT_DECLARE_ATTACKERS,PhaseType.COMBAT_DECLARE_BLOCKERS,PhaseType.END_OF_TURN};
            for(int type=0;type<6;type++){
                var lines=new ArrayList<>(List.of("Name:Candidate","ManaCost:"+(type==3?"X G":"2"),
                    "Types:"+new String[]{"Creature","Instant","Artifact","Creature","Creature","Creature"}[type],
                    "Oracle:Probe."));
                if(type!=1 && type!=2)lines.add(type==4?"PT:0/0":"PT:2/2");
                if(type==5){
                    lines.add("T:Mode$ ChangesZone | Origin$ Any | Destination$ Battlefield | ValidCard$ Card.Self | Execute$ Value | TriggerDescription$ When this creature enters, draw a card.");
                    lines.add("SVar:Value:DB$ Draw | NumCards$ 1 | Defined$ You");
                }
                var paper=new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common);
                for(int phase=0;phase<phases.length;phase++)for(int size:new int[]{0,4,5,9})
                for(int known=0;known<2;known++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Manifest"));
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    game.getPhaseHandler().devModeSet(phases[phase],phase<2?p:q,false,6);
                    var cards=new ArrayList<Card>();
                    for(int i=0;i<size;i++)cards.add(Card.fromPaperCard(paper,p));
                    p.getZone(ZoneType.Library).setCards(cards);
                    if(known==1 && size>0)cards.get(0).addMayLookTemp(p);
                    var spell=fixture(p,false,0,0,"");
                    spell.setType(CardType.parse(phase<2?"Sorcery":"Instant",false));
                    spell.setManaCost(forge.card.mana.ManaCost.get(2));
                    p.getZone(ZoneType.Hand).setCards(List.of(spell));
                    for(String api:List.of("Manifest","Cloak")){
                        var sa=forge.game.ability.AbilityFactory.getAbility("SP$ "+api+" | Cost$ 2 | Amount$ 1 | Defined$ TopOfLibrary | DefinedPlayer$ You | SpellDescription$ Test.",spell);
                        sa.setActivatingPlayer(p);
                        for(int j=0;j<3;j++){
                            int seed=cases.nextInt(1000000);
                            MyRandom.setRandom(new Random(seed));
                            var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                            out.printf("%s %d %d %d %d %d %d %d%n",api,type,phase,size,known,seed,
                                result.willingToPlay()?1:0,MyRandom.getRandom().nextInt(100));
                        }
                    }
                }
            }
        }
    }
}
