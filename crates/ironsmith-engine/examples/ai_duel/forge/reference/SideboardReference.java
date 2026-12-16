// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.deck.*;
import forge.game.player.PlayerOutcome;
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

public class SideboardReference extends Reference {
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

            String[] types={"Creature","Creature","Creature","Artifact Creature","Instant","Sorcery","Planeswalker","Artifact","Land","Enchantment","Creature","Artifact"};
            String[] mana={"1 G","1 G","1 R","2","1 G","1 G","1 G","2","no cost","G R","G R","1 G"};
            var cards=new ArrayList<PaperCard>();
            for(int i=0;i<types.length*2;i++){
                int k=i%types.length;
                var lines=new ArrayList<>(List.of("Name:Card"+i,"Types:"+types[k],"ManaCost:"+mana[k],"Oracle:"));
                if(types[k].contains("Creature"))lines.add("PT:2/2");
                if(types[k].equals("Planeswalker"))lines.add("Loyalty:3");
                if(i==0||i==11)lines.add("A:AB$ Mana | Cost$ T | Produced$ G");
                cards.add(new PaperCard(CardRules.fromScript(lines),"???",CardRarity.Common));
            }
            var rng=new Random(7071);
            for(String name:List.of("Default","Cautious","Reckless","Experimental")){
                profile=name;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                rules.setAISideboardingEnabled(true);
                var match=new Match(rules,entries,"Sideboard"){
                    @Override public GameOutcome getLastOutcome(){
                        return result;
                    }
                };
                var game=new Game(entries,rules,match);
                var ai=(PlayerControllerAi)game.getPlayers().get(0).getController();
                for(int n=0;n<512;n++){
                    int seed=rng.nextInt(65536);
                    int winner=n%4==0?0:1;
                    for(int i=0;i<2;i++)game.getPlayers().get(i).getStats().setOutcome(i==winner?PlayerOutcome.win():PlayerOutcome.concede());
                    result=new GameOutcome(GameEndReason.Draw,game.getPlayers());
                    var deck=new Deck("Probe");
                    for(int i=0;i<12;i++){
                        deck.getMain().add(cards.get(i),1+rng.nextInt(4));
                        if(rng.nextBoolean()||i==1)deck.getOrCreate(DeckSection.Sideboard).add(cards.get(12+i),1+rng.nextInt(2));
                    }
                    if(n%7==0)deck.setAiHints("SideboardingPlan$Card0->Card13;Card9->Card23");
                    var type=n%13==0?GameType.Draft:GameType.Constructed;
                    MyRandom.setRandom(new Random(seed));
                    var result=ai.sideboard(deck,type,"");
                    out.printf("%s %d %d ",name,n,seed);
                    for(var list:Arrays.asList(deck.getMain().toFlatList(),deck.get(DeckSection.Sideboard).toFlatList(),result)){
                        if(list==null)out.print("-");
                        else for(var c:list)out.print((char)('a'+cards.indexOf(c)));
                        out.print(" ");
                    }
                    out.println(MyRandom.getRandom().nextInt(100));
                }
            }
        }
    }
    static GameOutcome result;
}
