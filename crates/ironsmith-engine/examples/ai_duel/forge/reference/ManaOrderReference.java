// SPDX-License-Identifier: GPL-3.0-or-later
// Probe ComputerUtilMana.payManaCost: the source ordering of
// sortManaAbilities, the AIPreference ManaFrom, AIManaPref and
// AIPaymentPreference hints, ManaNeededToAvoidNegativeEffect, the targeted
// sacrifice exclusion, Phyrexian life payments and the AI_SpellsNeedExtraMana
// check of ComputerUtilCost.canPayCost.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;

public class ManaOrderReference extends ControlReference {
    static String res;

    static Card script(Player owner,String path,String... drop){
        try{
            var lines=new ArrayList<>(Files.readAllLines(Path.of(res,path)));
            // Remove the named parameter from every ability line.
            for(String param:drop){
                lines.replaceAll(l->l.replaceAll("\\s*\\|\\s*"+param+"\\$[^|]*",""));
            }
            return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
        }catch(Exception e){throw new RuntimeException(e);}
    }

    static Card card(Player owner,String file,String... drop){
        return script(owner,"cardsfolder/"+file.charAt(0)+"/"+file+".txt",drop);
    }

    static Card synth(Player owner,String name,String cost,String types,String... extra){
        var lines=new ArrayList<>(List.of("Name:"+name,"ManaCost:"+cost,"Types:"+types,"Oracle:Test."));
        if(types.contains("Creature"))lines.add("PT:2/2");
        lines.addAll(List.of(extra));
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    static Card source(Player p,char k){
        var c=switch(k){
            case 'F'->card(p,"forest");
            case 'S'->card(p,"swamp");
            case 'I'->card(p,"island");
            case 'M'->card(p,"mountain");
            case 'W'->card(p,"adarkar_wastes");
            case 'E'->card(p,"llanowar_elves");
            case 'P'->card(p,"rogues_passage");
            case 'Z'->card(p,"snow_covered_swamp");
            case 'Y'->card(p,"snow_covered_forest");
            case 'T'->script(p,"tokenscripts/c_a_treasure_sac.txt");
            case 'G'->card(p,"forest");
            case 'B'->card(p,"barren_moor");
            case 'V'->card(p,"treetop_village");
            case 'C'->card(p,"mana_confluence");
            case 'H'->card(p,"horizon_canopy");
            case 'R'->card(p,"sylvan_caryatid");
            case 'K'->card(p,"faerie_conclave");
            default->throw new AssertionError(k);
        };
        c.setSickness(false);
        return c;
    }

    static Game game(){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"ManaOrder"));
        game.setAge(GameStage.Play);
        return game;
    }

    // Spell hosts of the ordering section.
    static Card host(Player p,int i){
        return switch(i){
            case 0->synth(p,"Probe1G","1 G","Creature");
            case 1->synth(p,"Probe2","2","Artifact");
            case 2->synth(p,"Probe1U","1 U","Creature");
            case 3->synth(p,"ProbeW","W","Creature");
            case 4->card(p,"garenbrig_paladin");
            case 5->card(p,"tin_street_hooligan");
            case 6->card(p,"blood_on_the_snow");
            case 7->card(p,"pirates_landing");
            case 8->card(p,"jaded_sell_sword");
            case 9->card(p,"dismember");
            // AIPhyrexianPayment$ Never is not recognized from compiled
            // effects, so the comparison removes it from Gitaxian Probe.
            case 10->card(p,"gitaxian_probe","AIPhyrexianPayment");
            case 11->card(p,"shatter");
            case 12->card(p,"genju_of_the_cedars");
            default->throw new AssertionError(i);
        };
    }

    static List<Card> hand(Player p,String hand){
        var cards=new ArrayList<Card>();
        for(char k:hand.toCharArray()){
            if(k=='U')cards.add(synth(p,"HandU","U U","Creature"));
            if(k=='G')cards.add(synth(p,"HandG","G G","Creature"));
        }
        return cards;
    }

    // Payment record: whether the test payment succeeds, then the real
    // payment's result, each source's state and the remaining life.
    static String pay(SpellAbility sa,Player p,List<Card> board){
        boolean test=ComputerUtilMana.canPayManaCost(sa,p,0,false);
        if(!test)return "0";
        boolean paid=ComputerUtilMana.payManaCost(sa.getPayCosts(),p,sa,false);
        var states=new StringBuilder();
        for(Card c:board){
            states.append(!c.isInPlay()?'s':c.isTapped()?'t':'u');
        }
        return "1 "+(paid?1:0)+" "+(states.length()==0?"-":states)+" "+p.getLife();
    }

    static List<Card> lay(Player p,String board){
        var cards=new ArrayList<Card>();
        if(!board.equals("-"))for(char k:board.toCharArray())cards.add(source(p,k));
        return cards;
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.ARTIFACT_TYPES.add("Treasure");
        for(String t:List.of("Plains","Island","Swamp","Mountain","Forest"))CardType.Constant.BASIC_TYPES.add(t);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        var orderBoards=List.of("FF","FW","WF","FE","EF","FP","PF","FFE","EFF","FWE","WIF","FEP","PEF","IWF","FFFFE","EFFFI","FFFFF","YFFFIM","MMF","FMM","MFE","WW","WWI");
        var hands=List.of("-","U","G","UG");
        var snowBoards=List.of("ZZSSYYF","SSZZFFY","ZSZSFYF","SZZSFFYY","SSSSZZ","SSZZYY","ZZZSSF");
        var treasureBoards=List.of("MT","TM","MTT","TTM","FTT","TT","MFFT","TFMF","TTFM","TTTM","FFFTT");
        var costBoards=List.of("VE","EV","FVE","EVF","VEF","BS","SB","BSS","SBS","SSB","BFS","CF","FC","CFF","FCI","CIF","HF","FH","HFI","IHF","CWE","EIV","CH","HC","WCF","ER","RE","ERF","FRE","REF","EFR","FIB","FBI","IFB","FKE","FEK","KE","IKE","KFE");
        var phyrexianBoards=List.of("-","S","SS","SSS","F","SF","FS","FF","FFF","I","II","IS","SI","ISF");
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int seed=0;seed<4;seed++){
                    // Source ordering, adamant and ManaNeededToAvoidNegativeEffect.
                    for(int spell=0;spell<6;spell++)for(String board:orderBoards)for(String held:hands){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                        var host=host(p,spell);
                        var cards=hand(p,held);
                        cards.add(host);
                        p.getZone(ZoneType.Hand).setCards(cards);
                        var field=lay(p,board);
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        var sa=host.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        out.printf("A %s %d %d %s %s %s%n",mode,seed,spell,board,held,pay(sa,p,field));
                    }
                    // ManaFrom Snow and Treasure.
                    for(int spell=6;spell<9;spell++)for(String board:spell==6?snowBoards:treasureBoards){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                        var host=host(p,spell);
                        p.getZone(ZoneType.Hand).setCards(List.of(host));
                        var field=lay(p,board);
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        var sa=host.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        out.printf("B %s %d %d %s %s%n",mode,seed,spell,board,pay(sa,p,field));
                    }
                    // Phyrexian mana paid with mana or 2 life.
                    for(int spell=9;spell<11;spell++)for(String board:phyrexianBoards)for(int life:new int[]{2,3,5,20}){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                        p.setLife(life,null);
                        var host=host(p,spell);
                        p.getZone(ZoneType.Hand).setCards(List.of(host));
                        var field=lay(p,board);
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        var sa=host.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        out.printf("P %s %d %d %s %d %s%n",mode,seed,spell,board,life,pay(sa,p,field));
                    }
                    // A sacrificed source the spell targets.
                    for(String board:List.of("TM","MT","TMF","TTM","MTT","TFM")){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                        var host=host(p,11);
                        p.getZone(ZoneType.Hand).setCards(List.of(host));
                        var field=lay(p,board);
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        var sa=host.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        sa.getTargets().add(field.get(board.indexOf('T')));
                        MyRandom.setRandom(new Random(seed));
                        out.printf("T %s %d %s %s%n",mode,seed,board,pay(sa,p,field));
                    }
                    // Genju of the Cedars: its animation and casting it on a Forest.
                    for(String board:List.of("G","GF","FG","GFF","GM","MG","GW","GE")){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                        var field=lay(p,board);
                        var genju=host(p,12);
                        var all=new ArrayList<>(field);
                        all.add(genju);
                        p.getZone(ZoneType.Battlefield).setCards(all);
                        genju.attachToEntity(field.get(board.indexOf('G')),null);
                        var sa=genju.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.Animate).findFirst().get();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        out.printf("G %s %d %s %s%n",mode,seed,board,pay(sa,p,field));
                    }
                    for(String board:List.of("F","FF","FFM","FM","MF","FFF","FE","FW")){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                        var host=host(p,12);
                        p.getZone(ZoneType.Hand).setCards(List.of(host));
                        var field=lay(p,board);
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        var sa=host.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        sa.getTargets().add(field.get(0));
                        MyRandom.setRandom(new Random(seed));
                        out.printf("H %s %d %s %s%n",mode,seed,board,pay(sa,p,field));
                    }
                    // AI_SpellsNeedExtraMana: Nether Void and Spelltithe
                    // Enforcer; Rhystic Study asks for mana without the hint.
                    for(int taxers=0;taxers<7;taxers++)for(int uncounterable=0;uncounterable<2;uncounterable++)for(int lands=1;lands<=6;lands++){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        var q=game.getPlayers().get(1);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                        var host=uncounterable==1
                            ?synth(p,"Probe1G","1 G","Creature","R:Event$ Counter | ValidCard$ Card.Self | ValidSA$ Spell | Layer$ CantHappen | Description$ This spell can't be countered.")
                            :synth(p,"Probe1G","1 G","Creature");
                        p.getZone(ZoneType.Hand).setCards(List.of(host));
                        p.getZone(ZoneType.Battlefield).setCards(lay(p,"FFFFFF".substring(0,lands)));
                        var mine=new ArrayList<Card>();
                        var theirs=new ArrayList<Card>();
                        switch(taxers){
                            case 1->mine.add(card(p,"nether_void"));
                            case 2->theirs.add(card(q,"nether_void"));
                            case 3->theirs.add(card(q,"spelltithe_enforcer"));
                            case 4->mine.add(card(p,"spelltithe_enforcer"));
                            case 5->{theirs.add(card(q,"nether_void"));theirs.add(card(q,"spelltithe_enforcer"));}
                            case 6->theirs.add(card(q,"rhystic_study"));
                            default->{}
                        }
                        p.getZone(ZoneType.Battlefield).setCards(concat(p.getCardsIn(ZoneType.Battlefield),mine));
                        q.getZone(ZoneType.Battlefield).setCards(theirs);
                        var sa=host.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        boolean can=ComputerUtilCost.canPayCost(sa,p,false);
                        out.printf("X %s %d %d %d %d %d%n",mode,seed,taxers,uncounterable,lands,can?1:0);
                    }
                    // Scores that depend on the zone of an ability or on
                    // combat, and the cost categories of the sources.
                    for(int spell=0;spell<4;spell++)for(String board:costBoards)for(int main=1;main<=2;main++)for(String held:List.of("-","U")){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        game.getPhaseHandler().devModeSet(main==1?PhaseType.MAIN1:PhaseType.MAIN2,p,false,5);
                        var host=host(p,spell);
                        var cards=hand(p,held);
                        cards.add(host);
                        p.getZone(ZoneType.Hand).setCards(cards);
                        var field=lay(p,board);
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        var sa=host.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        out.printf("C %s %d %d %s %d %s %s%n",mode,seed,spell,board,main,held,pay(sa,p,field));
                    }
                }
            }
        }
    }

    static List<Card> concat(Iterable<Card> a,List<Card> b){
        var all=new ArrayList<Card>();
        a.forEach(all::add);
        all.addAll(b);
        return all;
    }
}
