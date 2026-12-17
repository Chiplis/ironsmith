// SPDX-License-Identifier: GPL-3.0-or-later
// SpecialAiLogic.doPongifyLogic (Pongify, Rapid Hybridization, Crib Swap),
// the Polymorph logic of DestroyAi, and ChangeZoneAi's SacAndUpgrade
// (Birthing Pod, Natural Order) and SacAndRetFromGrave (Recurring
// Nightmare) logics, run through canPlayWithSubs on synthetic boards.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.card.CardLists;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;

public class PongifyReference extends ControlReference {
    static String res;

    static Card script(Player p,String file,String set)throws Exception{
        var lines=Files.readAllLines(Path.of(res,"cardsfolder",file.substring(0,1),file+".txt"));
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),set,CardRarity.Common),p);
    }

    static Card synthetic(Player p,String... lines){
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(lines)),"TST",CardRarity.Common),p);
    }

    // Threats 1-5 (k/k for k), a 2/2 indestructible (I), a 2/2 that can't
    // attack or block (U), a tapped Threat5 (T) and green k/k creatures of
    // mana value k (a-e).
    static List<Card> cards(Player p,String group){
        var out=new ArrayList<Card>();
        for(char k:group.toCharArray()){
            if(k=='-')continue;
            Card c;
            if(k>='1'&&k<='5')c=CurveReference.card(p,k-'0');
            else if(k=='I')c=FightReference.army(p,"I").get(0);
            else if(k=='T'){
                c=CurveReference.card(p,5);
                c.setTapped(true);
            }else if(k=='U')c=synthetic(p,"Name:Useless","ManaCost:2","Types:Creature","PT:2/2","K:CARDNAME can't attack or block.","Oracle:");
            else{
                int n=k-'a'+1;
                c=synthetic(p,"Name:Green"+n,"ManaCost:"+(n>1?(n-1)+" G":"G"),"Types:Creature","PT:"+n+"/"+n,"Oracle:");
            }
            c.setSickness(false);
            out.add(c);
        }
        return out;
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        CardType.Constant.CREATURE_TYPES.addAll(List.of("Ape","Frog","Lizard","Shapeshifter"));
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        var tokens=Files.createTempDirectory("forge-tokens");
        tokens.toFile().deleteOnExit();
        for(String script:List.of("g_3_3_ape","g_3_3_frog_lizard","c_1_1_shapeshifter_changeling")){
            var file=script+".txt";
            Files.copy(Path.of(args[0],"tokenscripts",file),tokens.resolve(file));
            tokens.resolve(file).toFile().deleteOnExit();
        }
        var edition=Files.createTempDirectory("forge-edition");
        edition.toFile().deleteOnExit();
        for(String file:List.of("Double Masters.txt","Gatecrash.txt")){
            Files.copy(Path.of(args[0],"editions",file),edition.resolve(file));
            edition.resolve(file).toFile().deleteOnExit();
        }
        new forge.StaticData(new forge.CardStorageReader(path,null,false),new forge.CardStorageReader(tokens.toString(),null,false),null,null,edition.toString(),path,path,path,"LATEST_ART_ALL_EDITIONS",false,true,false,false);
        try(var out=new PrintWriter(args[1])){
            // Removal that compensates the controller, and Polymorph.
            // Windows: 0 our main 1, 1 the opponent's main 1, 2 our main 2,
            // 3 the opponent's main 1 with their removal targeting our
            // first creature on the stack.
            for(String mode:List.of("Default","Cautious","Reckless","Experimental"))
            for(String source:List.of("P","R","C","M"))
            for(String theirs:List.of("-","4","5","T","1","2","I","45"))
            for(String ours:List.of("-","1","4","U","I","41"))
            for(int window=0;window<4;window++){
                if(source.equals("M")&&(window==1||window==3))continue;
                if(window==3&&ours.equals("-"))continue;
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Pongify"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var foes=cards(q,theirs);
                var mine=cards(p,ours);
                q.getZone(ZoneType.Battlefield).setCards(foes);
                p.getZone(ZoneType.Battlefield).setCards(mine);
                var all=new ArrayList<Card>(foes);
                all.addAll(mine);
                var host=switch(source){
                    case "P" -> script(p,"pongify","2XM");
                    case "R" -> script(p,"rapid_hybridization","GTC");
                    case "C" -> script(p,"crib_swap","2XM");
                    default -> script(p,"polymorph","2XM");
                };
                p.getZone(ZoneType.Hand).setCards(List.of(host));
                game.getPhaseHandler().devModeSet(window==2?PhaseType.MAIN2:PhaseType.MAIN1,window==0||window==2?p:q,false,7);
                if(window==3){
                    var spell=synthetic(q,"Name:Removal","ManaCost:1 B","Types:Instant","A:SP$ Destroy | ValidTgts$ Creature | SpellDescription$ Destroy target creature.","Oracle:Destroy target creature.");
                    var kill=spell.getFirstSpellAbility();
                    kill.setActivatingPlayer(q);
                    kill.getTargets().add(mine.get(0));
                    game.getStack().add(kill);
                }
                var sa=host.getFirstSpellAbility();
                sa.setActivatingPlayer(p);
                for(int seed=0;seed<4;seed++){
                    sa.resetTargets();
                    MyRandom.setRandom(new Random(seed));
                    var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    int result=-1;
                    if(decision.willingToPlay()){
                        var target=sa.getTargets().getFirstTargetedCard();
                        result=target==null?-2:all.indexOf(target);
                    }
                    out.printf("S %s %s %s %s %d %d %d%n",mode,source,theirs,ours,window,seed,result);
                }
            }
            // SacAndUpgrade and SacAndRetFromGrave in our main phases.
            for(String mode:List.of("Default","Cautious","Reckless","Experimental"))
            for(String source:List.of("B","N","Q"))
            for(String ours:List.of("-","1","2","12","a","ab","1d"))
            for(String library:source.equals("Q")?List.of("-"):List.of("-","2","3","5","b","e","2e"))
            for(String grave:source.equals("Q")?List.of("-","1","3","5","51"):List.of("-"))
            for(int window=0;window<2;window++){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"Upgrade"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var mine=cards(p,ours);
                var books=cards(p,library);
                var dead=cards(p,grave);
                Card host;
                if(source.equals("N")){
                    host=script(p,"natural_order","TST");
                    p.getZone(ZoneType.Hand).setCards(List.of(host));
                }else{
                    host=script(p,source.equals("B")?"birthing_pod":"recurring_nightmare","TST");
                    mine.add(host);
                }
                p.getZone(ZoneType.Battlefield).setCards(mine);
                p.getZone(ZoneType.Library).setCards(books);
                p.getZone(ZoneType.Graveyard).setCards(dead);
                var all=new ArrayList<Card>(mine);
                all.addAll(dead);
                game.getPhaseHandler().devModeSet(window==0?PhaseType.MAIN1:PhaseType.MAIN2,p,false,7);
                var sa=host.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.ChangeZone).findFirst().get();
                sa.setActivatingPlayer(p);
                var definedSac=host.getSVar("AIPreference").split("\\$")[1];
                for(int seed=0;seed<4;seed++){
                    sa.resetTargets();
                    host.removeSVar("AIPreferenceOverride");
                    MyRandom.setRandom(new Random(seed));
                    var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    int cmc=-1,sacrificed=-1,target=-1;
                    if(decision.willingToPlay()){
                        var override=host.getSVar("AIPreferenceOverride");
                        if(!override.isEmpty())cmc=Integer.parseInt(override.substring(override.indexOf("cmcEQ")+5));
                        var list=CardLists.getValidCards(p.getCardsIn(ZoneType.Battlefield),definedSac,p,host,sa);
                        var pick=ComputerUtil.getCardPreference(p,host,"SacCost",new CardCollection(list),sa);
                        sacrificed=pick==null?-2:all.indexOf(pick);
                        var t=sa.getTargets().getFirstTargetedCard();
                        target=t==null?-2:all.indexOf(t);
                    }
                    out.printf("U %s %s %s %s %s %d %d %d %d %d %d%n",mode,source,ours,library,grave,window,seed,
                        decision.willingToPlay()?1:0,cmc,sacrificed,target);
                }
            }
        }
    }
}
