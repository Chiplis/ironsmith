// SPDX-License-Identifier: GPL-3.0-or-later
// ComputerUtilCard.chooseColor and PlayerControllerAi.chooseCardName on
// real card scripts. Opposing cards are only on the battlefield or in the
// graveyard, so the answers never depend on the opponent's hidden zones.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.card.Card;
import forge.game.combat.Combat;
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

public class ColorChoiceReference extends ControlReference {
    static String res;

    // Our library|our hand|our battlefield|their battlefield|their graveyard.
    static final String[] BOARDS={
        "G,G,G|G|G,G|R,R|R",
        "U,U,W,W|U|W|B,B,G|B",
        "R,R,G,G|R|G|W,W,W,U|U",
        "B,B,B||B,R|G,G|G,W",
        "WU,WU,W|U||R,BR|B",
        "||||",
        "G,G,G,G,R|G|G|eU,eU|G",
        "2R,2R,3R|W|W|5G,1G|",
        "W,W,W|W|W,W|W,U,U|",
        "G,G|R,R,R|G|B|",
        "1B,1B,4G,2U|R|2W,3W|4U,1U,1W|5R",
        "L,L,4G,G,5U|eB|L,aB|L,3R,3G,G|L",
    };
    static final String[][] COLOR_CARDS={
        {"Iona","i/iona_shield_of_emeria","ChooseColor"},
        {"Voice","v/voice_of_all","ChooseColor"},
        {"Blessing","b/benevolent_blessing","ChooseColor"},
        {"Painter","p/painters_servant","ChooseColor"},
        {"Quirion","q/quirion_elves","ChooseColor"},
        {"Heath","t/thriving_heath","ChooseColor"},
        {"Banner","h/heraldic_banner","ChooseColor"},
        {"Moat","t/teferis_moat","ChooseColor"},
        {"Tablet","t/tablet_of_the_guilds","ChooseColors"},
        {"Hall","h/hall_of_gemstone","TrigChoose"},
        {"Akroma","a/akromas_blessing",""},
        {"Wash","w/wash_out",""},
    };
    static final String[][] NAME_CARDS={
        {"Mage","m/meddling_mage","DBNameCard"},
        {"Conundrum","c/conundrum_sphinx","EachName"},
        {"Ambassador","s/sphinx_ambassador","DBName"},
    };

    static final String[][] KEYWORDS={
        {"Flying","Trample","Haste"},
        {"Indestructible","Lifelink"},
        {"Flying","Vigilance","Deathtouch","Lifelink"},
        {"Hexproof","Indestructible"},
        {"Double Strike","Protection from red","Vigilance"},
    };

    static Card script(Player owner,String file)throws Exception{
        var lines=Files.readAllLines(Path.of(res,"cardsfolder",file+".txt"));
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    // [generic][e|a]colors, or L for a colorless land.
    static Card token(Player owner,String t){
        List<String> lines=new ArrayList<>();
        if(t.equals("L")){
            lines.addAll(List.of("Name:LandProbe","ManaCost:no cost","Types:Land"));
        }else{
            int i=0;
            while(i<t.length()&&Character.isDigit(t.charAt(i)))i++;
            int generic=i==0?0:Integer.parseInt(t.substring(0,i));
            String type="Creature";
            if(i<t.length()&&t.charAt(i)=='e'){type="Enchantment";i++;}
            else if(i<t.length()&&t.charAt(i)=='a'){type="Artifact";i++;}
            String colors=t.substring(i);
            var cost=new StringBuilder();
            if(generic>0||colors.isEmpty())cost.append(generic).append(' ');
            for(char c:colors.toCharArray())cost.append(c).append(' ');
            int cmc=generic+colors.length();
            lines.addAll(List.of("Name:Card"+t,"ManaCost:"+cost.toString().trim(),"Types:"+type));
            if(type.equals("Creature"))lines.add("PT:"+Math.max(1,cmc)+"/"+Math.max(1,cmc));
        }
        lines.add("Oracle:Test.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    static List<Card> group(Player owner,String spec){
        var cards=new ArrayList<Card>();
        if(spec.isEmpty())return cards;
        for(String t:spec.split(","))cards.add(token(owner,t));
        return cards;
    }

    // Combat 1 puts the opposing creatures into an attack on us during
    // their declare blockers step.
    static void board(Game game,Player p,Player q,Card source,String spec,int combat){
        var parts=spec.split("\\|",-1);
        p.getZone(ZoneType.Library).setCards(group(p,parts[0]));
        p.getZone(ZoneType.Hand).setCards(group(p,parts[1]));
        var ours=group(p,parts[2]);
        if(source!=null)ours.add(0,source);
        p.getZone(ZoneType.Battlefield).setCards(ours);
        var theirs=group(q,parts[3]);
        q.getZone(ZoneType.Battlefield).setCards(theirs);
        q.getZone(ZoneType.Graveyard).setCards(group(q,parts[4]));
        q.getZone(ZoneType.Library).setCards(List.of());
        q.getZone(ZoneType.Hand).setCards(List.of());
        for(var c:ours)c.setSickness(false);
        for(var c:theirs)c.setSickness(false);
        var ph=game.getPhaseHandler();
        if(combat==0){
            ph.devModeSet(PhaseType.MAIN1,p,false,5);
            ph.setCombat(null);
        }else{
            ph.devModeSet(PhaseType.COMBAT_DECLARE_BLOCKERS,q,false,5);
            var fight=new Combat(q);
            for(var c:theirs)if(c.isCreature())fight.addAttacker(c,p);
            ph.setCombat(fight);
        }
    }

    static SpellAbility ability(Card host,String svar){
        var sa=svar.isEmpty()?host.getFirstSpellAbility():AbilityFactory.getAbility(host.getSVar(svar),host);
        sa.setActivatingPlayer(host.getController());
        return sa;
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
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
            profile="Default";
            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"ColorChoice"));
            var p=game.getPlayers().get(0);
            var q=game.getPlayers().get(1);
            for(var card:COLOR_CARDS){
                for(int b=0;b<BOARDS.length;b++)for(int combat=0;combat<2;combat++){
                    var host=script(p,card[1]);
                    board(game,p,q,host,BOARDS[b],combat);
                    var sa=ability(host,card[2]);
                    // ChooseColorEffect.resolve: Exclude$ and TwoColors$.
                    var choices=new ArrayList<>(MagicColor.Constant.ONLY_COLORS);
                    if(sa.hasParam("Exclude"))for(String s:sa.getParam("Exclude").split(","))choices.remove(s);
                    int min=sa.hasParam("TwoColors")?2:1;
                    var chosen=p.getController().chooseColors("",sa,min,min,ColorSet.fromNames(choices));
                    var names=new ArrayList<String>();
                    for(var c:chosen)names.add(c.getName());
                    out.printf("C %s %d %d %s%n",card[0],b,combat,String.join(",",names));
                }
            }
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                entries=List.of(registered("A"),registered("B"));
                game=new Game(entries,rules,new Match(rules,entries,"CardName"));
                p=game.getPlayers().get(0);
                q=game.getPlayers().get(1);
                // PlayerControllerAi.chooseKeywordForPump for our 2/2.
                for(int set=0;set<KEYWORDS.length;set++)
                for(String has:List.of("","Flying","Indestructible","Lifelink"))
                for(String foe:List.of("-","U","T","F","R","E","UE"))
                for(int seed=0;seed<4;seed++){
                    var unit=Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(
                        "Name:Unit","ManaCost:2","Types:Creature","PT:2/2","Oracle:Test.")),"TST",CardRarity.Common),p);
                    if(!has.isEmpty())unit.addIntrinsicKeyword(has);
                    p.getZone(ZoneType.Hand).setCards(List.of());
                    p.getZone(ZoneType.Library).setCards(List.of());
                    p.getZone(ZoneType.Battlefield).setCards(List.of(unit));
                    var theirs=new ArrayList<Card>();
                    for(char k:foe.toCharArray()){
                        if(k=='-')continue;
                        var lines=new ArrayList<>(List.of("Name:Foe"+k,"Oracle:Test."));
                        if(k=='E')lines.addAll(List.of("ManaCost:R","Types:Enchantment"));
                        else lines.addAll(List.of("ManaCost:2","Types:Creature","PT:2/2"));
                        if(k=='F')lines.add("K:Flying");
                        if(k=='R')lines.add("K:Reach");
                        var c=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),q);
                        if(k=='T')c.setTapped(true);
                        theirs.add(c);
                    }
                    q.getZone(ZoneType.Battlefield).setCards(theirs);
                    q.getZone(ZoneType.Graveyard).setCards(List.of());
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                    var sa=AbilityFactory.getAbility("SP$ Pump | ValidTgts$ Creature | KWChoice$ "+String.join(",",KEYWORDS[set])+" | SpellDescription$ Pump.",unit);
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    String kw=p.getController().chooseKeywordForPump(List.of(KEYWORDS[set]),sa,"",unit);
                    out.printf("K %s %d %s %s %d %d|%d%n",mode,set,has.isEmpty()?"-":has,foe,seed,List.of(KEYWORDS[set]).indexOf(kw),MyRandom.getRandom().nextInt(100));
                }
                for(var card:NAME_CARDS){
                    for(int b=0;b<BOARDS.length;b++)for(int seed=0;seed<4;seed++){
                        // Sphinx Ambassador belongs to the opponent, who
                        // makes us name a card after combat damage.
                        boolean theirs=card[0].equals("Ambassador");
                        var host=script(theirs?q:p,card[1]);
                        board(game,p,q,null,BOARDS[b],0);
                        var zone=(theirs?q:p).getZone(ZoneType.Battlefield);
                        var field=new ArrayList<>(zone.getCards());
                        field.add(0,host);
                        zone.setCards(field);
                        var sa=AbilityFactory.getAbility(host.getSVar(card[2]),host);
                        sa.setActivatingPlayer(host.getController());
                        String valid=sa.hasParam("ValidCards")?sa.getParam("ValidCards"):"Card";
                        MyRandom.setRandom(new Random(seed));
                        String name=p.getController().chooseCardName(sa,x->true,valid,"");
                        out.printf("N %s %s %d %d %s|%d%n",mode,card[0],b,seed,name,MyRandom.getRandom().nextInt(100));
                    }
                }
            }
        }
    }
}
