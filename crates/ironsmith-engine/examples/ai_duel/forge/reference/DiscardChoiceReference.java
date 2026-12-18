// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;

// Records DiscardAi.checkApiLogic and chkDrawback (with DrawAi for a looting
// draw) and AiController.getCardsToDiscard for the DiscardUncastableAndExcess,
// UnlessAtLife.N and Always logics. Our hands mix lands, cards we can't cast
// with three Forests and castable spells.
public class DiscardChoiceReference extends ControlReference {
    static String res;

    static PaperCard script(String path) throws Exception {
        return new PaperCard(CardRules.fromScript(Files.readAllLines(Path.of(res,"cardsfolder",path))),"TST",CardRarity.Common);
    }

    static PaperCard rules(String... lines) {
        var all=new ArrayList<>(List.of(lines));
        all.add("Oracle:Test.");
        return new PaperCard(CardRules.fromScript(all),"TST",CardRarity.Common);
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        res=args[0];
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        var forest=rules("Name:Forest","ManaCost:no cost","Types:Basic Land Forest");
        var kinds=Map.of(
            'L',forest,
            'G',rules("Name:Giant","ManaCost:6","Types:Creature Giant","PT:6/6"),
            'S',rules("Name:Epic","ManaCost:6","Types:Sorcery","A:SP$ Draw | NumCards$ 1 | SpellDescription$ Draw."),
            'c',rules("Name:Bear","ManaCost:2","Types:Creature Bear","PT:2/2"),
            's',rules("Name:Peek","ManaCost:1","Types:Sorcery","A:SP$ Draw | NumCards$ 1 | SpellDescription$ Draw."));
        var opposing=rules("Name:Ogre","ManaCost:3","Types:Creature Ogre","PT:3/3");
        // Cast in order: Mind Rot, Faithless Looting, Illuminate History, Last Rites.
        var spells=List.of(script("m/mind_rot.txt"),script("f/faithless_looting.txt"),
            script("i/illuminate_history.txt"),script("l/last_rites.txt"));
        var fervent=script("f/fervent_mastery.txt");
        var onyx=script("p/professor_onyx.txt");
        var mox=script("m/mox_diamond.txt");
        var hands=List.of("-","L","G","S","cs","LL","LG","LS","Lcs","GS","LGc","LLGs","GSc",
            "LLGSc","LLLLL","LLLLLG","LLLLLcs","LLLLLGS","LcsGS");
        var windows=List.of(PhaseType.MAIN1,PhaseType.MAIN2,PhaseType.END_OF_TURN);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int window=0;window<3;window++)for(String hand:hands)for(int opp:new int[]{0,1,3})
                for(int seed=0;seed<4;seed++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"DiscardChoice"));
                    game.setAge(GameStage.Play);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    game.getPhaseHandler().devModeSet(windows.get(window),window==2?q:p,false,6);
                    var lands=new ArrayList<Card>();
                    for(int i=0;i<3;i++)lands.add(Card.fromPaperCard(forest,p));
                    p.getZone(ZoneType.Battlefield).setCards(lands);
                    for(var who:List.of(p,q)){
                        var library=new ArrayList<Card>();
                        for(int i=0;i<20;i++)library.add(Card.fromPaperCard(forest,who));
                        who.getZone(ZoneType.Library).setCards(library);
                    }
                    var theirs=new ArrayList<Card>();
                    for(int i=0;i<opp;i++)theirs.add(Card.fromPaperCard(opposing,q));
                    q.getZone(ZoneType.Hand).setCards(theirs);
                    var mine=new ArrayList<Card>();
                    for(char k:hand.toCharArray())if(k!='-')mine.add(Card.fromPaperCard(kinds.get(k),p));
                    String head=String.format("%s %d %s %d %d",mode,window,hand,opp,seed);
                    for(int k=0;k<spells.size();k++){
                        var card=Card.fromPaperCard(spells.get(k),p);
                        var inHand=new ArrayList<>(mine);
                        inHand.add(card);
                        p.getZone(ZoneType.Hand).setCards(inHand);
                        var sa=card.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        sa.resetTargets();
                        for(var sub=sa.getSubAbility();sub!=null;sub=sub.getSubAbility())sub.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        boolean cast=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                        Player target=null;
                        for(SpellAbility s=sa;s!=null&&target==null;s=s.getSubAbility())
                            target=s.getTargets().getFirstTargetedPlayer();
                        out.printf("%s C%d %d %d %d%n",head,k,cast?1:0,cast&&target!=null?target==p?0:1:-1,
                            MyRandom.getRandom().nextInt(100));
                    }
                    p.getZone(ZoneType.Hand).setCards(mine);
                    // The discard part of each spell, as DiscardEffect.resolve asks it.
                    var parts=new ArrayList<SpellAbility>();
                    var looting=Card.fromPaperCard(spells.get(1),p);
                    var rot=Card.fromPaperCard(spells.get(0),q);
                    parts.add(rot.getFirstSpellAbility());
                    parts.add(looting.getFirstSpellAbility().getSubAbility());
                    parts.add(Card.fromPaperCard(spells.get(2),p).getFirstSpellAbility());
                    parts.add(Card.fromPaperCard(spells.get(3),p).getFirstSpellAbility());
                    var mastery=Card.fromPaperCard(fervent,q);
                    parts.add(AbilityFactory.getAbility(mastery.getSVar("DBDiscard"),mastery));
                    for(int k=0;k<parts.size();k++){
                        var sa=parts.get(k);
                        sa.setActivatingPlayer(sa.getHostCard().getController());
                        choose(out,head+" D"+k,p,sa,mine,seed);
                    }
                    if(window!=0||opp!=0)continue;
                    var walker=Card.fromPaperCard(onyx,q);
                    var unless=AbilityFactory.getAbility(walker.getSVar("TrigDiscard"),walker);
                    unless.setActivatingPlayer(q);
                    for(int life:new int[]{1,5,6,7,12,20}){
                        p.setLife(life,null);
                        choose(out,head+" U"+life,p,unless,mine,seed);
                    }
                    p.setLife(20,null);
                    var diamond=Card.fromPaperCard(mox,p);
                    var always=AbilityFactory.getAbility(diamond.getSVar("PayBeforeETB"),diamond);
                    always.setActivatingPlayer(p);
                    choose(out,head+" A",p,always,mine,seed);
                }
            }
            byOpponent(out,spells.get(0));
        }
    }

    // DiscardMeByOpp. Rows "ByOpp <profile> <case> <hand> <seed> <chosen> <roll>":
    // R is the opponent's Mind Rot on us and M our own Mind Rot on us
    // (getCardsToDiscard), D and T our Duress and Thoughtseize at the
    // opponent's revealed hand (getCardsToDiscardFromOpponent).
    static void byOpponent(PrintWriter out,PaperCard rot)throws Exception{
        var kinds=new HashMap<Character,PaperCard>();
        kinds.put('L',rules("Name:Forest","ManaCost:no cost","Types:Basic Land Forest"));
        kinds.put('S',rules("Name:Epic","ManaCost:5","Types:Sorcery","A:SP$ Draw | NumCards$ 1 | SpellDescription$ Draw."));
        kinds.put('O',script("o/obstinate_baloth.txt"));
        kinds.put('T',script("g/guerrilla_tactics.txt"));
        kinds.put('b',script("l/lightning_bolt.txt"));
        kinds.put('g',script("b/bloodghast.txt"));
        kinds.put('X',script("l/loxodon_smiter.txt"));
        kinds.put('W',script("w/wilt_leaf_liege.txt"));
        kinds.put('P',script("p/psychic_purge.txt"));
        var duress=script("d/duress.txt");
        var seize=script("t/thoughtseize.txt");
        var ours=List.of("ObLS","bLSO","OT","TbLS","OTbS","bLSg","gObL","bSLL","ObSgT","LLLO","SbO","XbL");
        var theirs=List.of("XbW","XW","TbS","T","TP","gbX","gX","XWL","PS","Sb","TPb","bSX","LLX","WgbS","L");
        for(String mode:List.of("Default","Reckless")){
            profile=mode;
            for(int seed=0;seed<2;seed++){
                for(char kind:new char[]{'R','M','D','T'})
                for(String hand:kind=='R'||kind=='M'?ours:theirs){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"DiscardByOpp"));
                    game.setAge(GameStage.Play);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                    var lands=new ArrayList<Card>();
                    for(int i=0;i<3;i++)lands.add(Card.fromPaperCard(kinds.get('L'),p));
                    p.getZone(ZoneType.Battlefield).setCards(lands);
                    var discarder=kind=='R'||kind=='M'?p:q;
                    var cards=new ArrayList<Card>();
                    for(char k:hand.toCharArray())cards.add(Card.fromPaperCard(kinds.get(k),discarder));
                    discarder.getZone(ZoneType.Hand).setCards(cards);
                    SpellAbility sa;
                    if(kind=='R'||kind=='M'){
                        var caster=kind=='R'?q:p;
                        sa=Card.fromPaperCard(rot,caster).getFirstSpellAbility();
                        sa.setActivatingPlayer(caster);
                    }else{
                        sa=Card.fromPaperCard(kind=='D'?duress:seize,p).getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                    }
                    var valid=new CardCollection(forge.game.card.CardLists.getValidCards(cards,
                        sa.getParamOrDefault("DiscardValid","Card"),sa.getHostCard().getController(),sa.getHostCard(),sa));
                    int numCards=sa.hasParam("NumCards")?Integer.parseInt(sa.getParam("NumCards")):1;
                    int n=Math.min(valid.size(),numCards);
                    MyRandom.setRandom(new Random(seed));
                    var chosen=n==0?new CardCollection():p.getController().chooseCardsToDiscardFrom(discarder,sa,valid,n,n);
                    var sb=new StringBuilder();
                    for(var c:chosen)sb.append((char)('a'+cards.indexOf(c)));
                    out.printf("ByOpp %s %c %s %d %s %d%n",mode,kind,hand,seed,sb.length()==0?"-":sb,
                        MyRandom.getRandom().nextInt(100));
                }
            }
        }
    }

    // DiscardEffect TgtChoose bounds, then the chooser's getCardsToDiscard.
    // Prints the chosen cards as hand letters in order and the next roll.
    static void choose(PrintWriter out,String head,Player p,SpellAbility sa,List<Card> hand,int seed){
        var valid=new CardCollection(forge.game.card.CardLists.getValidCards(hand,
            sa.getParamOrDefault("DiscardValid","Card"),sa.getHostCard().getController(),sa.getHostCard(),sa));
        int numCards=sa.hasParam("NumCards")?Integer.parseInt(sa.getParam("NumCards")):1;
        int min=sa.hasParam("AnyNumber")||sa.hasParam("Optional")?0:Math.min(valid.size(),numCards);
        int max=sa.hasParam("AnyNumber")?valid.size():Math.min(valid.size(),numCards);
        MyRandom.setRandom(new Random(seed));
        var chosen=max==0?new CardCollection():p.getController().chooseCardsToDiscardFrom(p,sa,valid,min,max);
        var sb=new StringBuilder();
        for(var c:chosen)sb.append((char)('a'+hand.indexOf(c)));
        out.printf("%s %s %d%n",head,sb.length()==0?"-":sb,MyRandom.getRandom().nextInt(100));
    }
}
