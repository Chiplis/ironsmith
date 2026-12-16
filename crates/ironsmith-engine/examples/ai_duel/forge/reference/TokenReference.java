// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class TokenReference extends Reference {
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        var tokens=java.nio.file.Files.createTempDirectory("forge-tokens");
        tokens.toFile().deleteOnExit();
        String[] scripts={"r_1_1_goblin","r_1_1_elemental_haste"};
        for(String script:scripts){
            var file=script+".txt";
            java.nio.file.Files.copy(java.nio.file.Path.of(args[0],"tokenscripts",file),tokens.resolve(file));
            tokens.resolve(file).toFile().deleteOnExit();
        }
        var edition=java.nio.file.Files.createTempDirectory("forge-edition");
        edition.toFile().deleteOnExit();
        var file="Commander Masters.txt";
        java.nio.file.Files.copy(java.nio.file.Path.of(args[0],"editions",file),edition.resolve(file));
        edition.resolve(file).toFile().deleteOnExit();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),new forge.CardStorageReader(tokens.toString(),null,false),null,null,edition.toString(),path,path,path,"LATEST_ART_ALL_EDITIONS",false,true,false,false);
        try(var out=new PrintWriter(args[1])){
            for(String mode:new String[]{"Default","Reckless","Cautious","Experimental"}){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Token"));
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                for(int type=0;type<3;type++)for(int haste=0;haste<2;haste++){
                    String cardType=new String[]{"Sorcery","Instant","Artifact"}[type];
                    var text=CardRules.fromScript(List.of("Name:Generator","ManaCost:2","Types:"+cardType,
                        "A:"+(type==2?"AB":"SP")+"$ Token | TokenScript$ "+scripts[haste]+" | Cost$ 2 | SpellDescription$ Create a token.","Oracle:Create a token."));
                    var source=Card.fromPaperCard(new PaperCard(text,"CMM",CardRarity.Common),p);
                    p.getZone(ZoneType.Hand).setCards(type==2?List.of():List.of(source));
                    p.getZone(ZoneType.Battlefield).setCards(type==2?List.of(source):List.of());
                    var sa=source.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.Token).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    PhaseType[] steps={PhaseType.MAIN1,PhaseType.MAIN2,PhaseType.MAIN1,PhaseType.COMBAT_BEGIN,PhaseType.MAIN2,PhaseType.END_OF_TURN};
                    for(int phase=0;phase<(type==0?2:steps.length);phase++){
                        game.getPhaseHandler().devModeSet(steps[phase],phase<2?p:q,false,7);
                        for(int seed:new int[]{7,42,77,4096,0,1234,6789}){
                            MyRandom.setRandom(new Random(seed));
                            var answer=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                            out.printf("%s %d %d %d %d %s%n",profile,type,haste,phase,seed,answer.willingToPlay()?"cast":answer.decision().name());
                        }
                    }
                }
            }
        }
    }
}
