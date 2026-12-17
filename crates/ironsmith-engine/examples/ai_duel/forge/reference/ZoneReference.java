// SPDX-License-Identifier: GPL-3.0-or-later
// ChangeZoneAi: known-origin targets (Reanimate, Unearth, Raise Dead,
// Unsummon), hidden-origin casting (Demonic Tutor, Sneak Attack) and the
// card chosen at resolution, including NeverBounceItself on Kor Skyfisher
// and Azorius Chancery, Roaring Primadox without AILogic and
// BounceOwnTrigger on First Responder and Aviary Mechanic. Real card
// scripts come from the pinned checkout.
import forge.ai.*;
import forge.ai.ability.ChangeZoneAi;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;

public class ZoneReference extends ControlReference {
    static String res;
    static final Map<String,CardRules> scripts=new HashMap<>();

    static CardRules script(String file){
        return scripts.computeIfAbsent(file,f->{
            try{
                return CardRules.fromScript(Files.readAllLines(Path.of(res,"cardsfolder",f.substring(0,1),f+".txt")));
            }catch(Exception e){throw new RuntimeException(e);}
        });
    }

    static Card make(Player owner,char k){
        CardRules rules=switch(k){
            case 'K'->script("kor_skyfisher");
            case 'C'->script("azorius_chancery");
            case 'W'->script("man_o_war");
            case 'G'->script("sigrid_god_favored");
            case 'P'->script("roaring_primadox");
            case 'R'->script("first_responder");
            case 'V'->script("aviary_mechanic");
            default->scripts.computeIfAbsent(String.valueOf(k),key->{
                var lines=new ArrayList<>(List.of("Name:Probe"+k));
                switch(k){
                    case 'S'->lines.addAll(List.of("ManaCost:no cost","Types:Basic Land Swamp","Oracle:"));
                    case 'I'->lines.addAll(List.of("ManaCost:no cost","Types:Basic Land Island","Oracle:"));
                    case 'M'->lines.addAll(List.of("ManaCost:no cost","Types:Basic Land Mountain","Oracle:"));
                    case 'F'->lines.addAll(List.of("ManaCost:no cost","Types:Basic Land Forest","Oracle:"));
                    case 'E'->lines.addAll(List.of("ManaCost:3","Types:Enchantment","Oracle:"));
                    case 'L'->lines.addAll(List.of("ManaCost:2","Types:Artifact",
                        "A:AB$ ChangeZone | Cost$ T | Origin$ Hand | Destination$ Battlefield | ChangeType$ Land | ChangeNum$ 1 | Optional$ You | SpellDescription$ You may put a land card from your hand onto the battlefield.",
                        "Oracle:{T}: You may put a land card from your hand onto the battlefield."));
                    case 'X'->lines.addAll(List.of("ManaCost:6","Types:Creature","PT:4/4",
                        "T:Mode$ ChangesZone | Origin$ Any | Destination$ Battlefield | ValidCard$ Card.Self | Execute$ TrigLose | TriggerDescription$ When CARDNAME enters, you lose 4 life.",
                        "SVar:TrigLose:DB$ LoseLife | Defined$ You | LifeAmount$ 4",
                        "Oracle:When this creature enters, you lose 4 life."));
                    default->{
                        int n=k-'0';
                        if(n<1||n>9)throw new AssertionError(k);
                        lines.addAll(List.of("ManaCost:"+n,"Types:Creature","PT:"+n+"/"+n,"Oracle:"));
                    }
                }
                return CardRules.fromScript(lines);
            });
        };
        return Card.fromPaperCard(new PaperCard(rules,"TST",CardRarity.Common),owner);
    }

    static List<Card> cards(Player owner,String keys){
        var out=new ArrayList<Card>();
        for(char k:keys.toCharArray())if(k!='-')out.add(make(owner,k));
        return out;
    }

    static String key(Card c){
        if(c==null)return "-";
        var name=c.getName();
        if(name.equals("Kor Skyfisher"))return "K";
        if(name.equals("Azorius Chancery"))return "C";
        if(name.equals("Man-o'-War"))return "W";
        if(name.startsWith("Sigrid"))return "G";
        if(name.equals("Roaring Primadox"))return "P";
        if(name.equals("First Responder"))return "R";
        if(name.equals("Aviary Mechanic"))return "V";
        return name.substring(5);
    }

    static final String[] SPELLS={"reanimate","unearth","raise_dead","unsummon","demonic_tutor","sneak_attack"};

    static Game game(){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Zone"));
        game.setAge(GameStage.Play);
        return game;
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for(String t:List.of("Forest","Swamp","Island","Mountain","Plains"))CardType.Constant.BASIC_TYPES.add(t);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        final PhaseType[] WINDOWS={PhaseType.MAIN1,PhaseType.COMBAT_DECLARE_ATTACKERS,PhaseType.MAIN2,PhaseType.END_OF_TURN};
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                // Casting decisions and announced targets.
                for(int spell=0;spell<SPELLS.length;spell++)
                for(String grave:List.of("-","2","25","14X"))
                for(int lands=0;lands<4;lands++)
                for(String mine:List.of("-","2"))
                for(int window=0;window<WINDOWS.length;window++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var turn=window%2==0?p:q;
                    game.getPhaseHandler().devModeSet(WINDOWS[window],turn,false,7);
                    var host=Card.fromPaperCard(new PaperCard(script(SPELLS[spell]),"TST",CardRarity.Common),p);
                    var field=cards(p,"SIM"+mine);
                    var hand=cards(p,"S".repeat(lands));
                    if(spell==5){
                        field.add(host);
                        hand.addAll(cards(p,grave));
                        p.getZone(ZoneType.Graveyard).setCards(List.of());
                    }else{
                        hand.add(host);
                        p.getZone(ZoneType.Graveyard).setCards(cards(p,grave));
                    }
                    for(var c:field)c.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    p.getZone(ZoneType.Hand).setCards(hand);
                    p.getZone(ZoneType.Library).setCards(cards(p,"F2S5"));
                    q.getZone(ZoneType.Graveyard).setCards(cards(q,"3"));
                    var threat=cards(q,"4");
                    threat.get(0).setSickness(false);
                    q.getZone(ZoneType.Battlefield).setCards(threat);
                    q.getZone(ZoneType.Library).setCards(cards(q,"SSSS"));
                    if(window==1){
                        var combat=new Combat(q);
                        game.getPhaseHandler().setCombat(combat);
                        combat.addAttacker(threat.get(0),p);
                    }
                    SpellAbility sa=spell==5
                        ?host.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.ChangeZone).findFirst().orElseThrow()
                        :host.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    for(int seed=0;seed<4;seed++){
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        var target=sa.getTargets().getFirstTargetedCard();
                        String chosen=target==null?"-":(target.getOwner()==p?"0":"1")+key(target);
                        out.printf("C %s %d %s %d %s %d %d %d %s %s%n",mode,spell,grave,lands,mine,window,seed,
                            decision.willingToPlay()?1:0,decision.decision(),decision.willingToPlay()?chosen:"-");
                    }
                }
                // Mandatory entry triggers: the preferred target, then the
                // fallback to our own permanents, and ExileCombatThreat.
                for(char trigger:new char[]{'W','G'})
                for(String mine:List.of("-","2","5"))
                for(String theirs:List.of("-","1","3","13"))
                for(int window=0;window<WINDOWS.length;window++){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    game.getPhaseHandler().devModeSet(WINDOWS[window],window%2==0?p:q,false,7);
                    var host=make(p,trigger);
                    var field=cards(p,"SIM");
                    field.add(host);
                    field.addAll(cards(p,mine));
                    for(var c:field)c.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    var enemies=cards(q,theirs);
                    for(var c:enemies)c.setSickness(false);
                    q.getZone(ZoneType.Battlefield).setCards(enemies);
                    if(window==1){
                        var combat=new Combat(q);
                        game.getPhaseHandler().setCombat(combat);
                        for(var c:enemies)combat.addAttacker(c,p);
                    }
                    var sa=host.getTriggers().get(0).ensureAbility();
                    sa.setActivatingPlayer(p);
                    out.printf("T %s %c %s %s %d ",mode,trigger,mine,theirs,window);
                    for(int seed=0;seed<4;seed++){
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        boolean play=SpellApiToAi.Converter.get(sa).doTrigger(p,sa,true);
                        var target=sa.getTargets().getFirstTargetedCard();
                        out.print(" "+(play?1:0)+(target==null?"-":(target.getOwner()==p?"0":"1")+key(target)));
                    }
                    out.println();
                }
                // Cards chosen at resolution of a hidden-origin change.
                for(int kind=0;kind<4;kind++){
                    var configs=switch(kind){
                        case 0->List.of("F","F2","25F","135","2XF5","S36","FS");
                        case 1->List.of("2","25","14X","53","X");
                        case 2->List.of("-","S","2","E","S2E","SS","5E");
                        default->List.of("-","S","SS","SI","2S");
                    };
                    var hands=kind==0?List.of("-","S","SS","SSS","2"):List.of("-");
                    for(String config:configs)for(String held:hands){
                        var game=game();
                        var p=game.getPlayers().get(0);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                        var field=cards(p,"SIM");
                        p.getZone(ZoneType.Hand).setCards(cards(p,held));
                        Card host;
                        SpellAbility sa;
                        ZoneType destination;
                        List<ZoneType> origin;
                        CardCollection fetch;
                        switch(kind){
                            case 0->{
                                host=Card.fromPaperCard(new PaperCard(script("demonic_tutor"),"TST",CardRarity.Common),p);
                                sa=host.getFirstSpellAbility();
                                p.getZone(ZoneType.Library).setCards(cards(p,config));
                                fetch=new CardCollection(p.getCardsIn(ZoneType.Library));
                                destination=ZoneType.Hand;
                                origin=List.of(ZoneType.Library);
                            }
                            case 1->{
                                host=Card.fromPaperCard(new PaperCard(script("sneak_attack"),"TST",CardRarity.Common),p);
                                field.add(host);
                                sa=host.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.ChangeZone).findFirst().orElseThrow();
                                p.getZone(ZoneType.Hand).setCards(cards(p,config));
                                fetch=new CardCollection(p.getCardsIn(ZoneType.Hand));
                                destination=ZoneType.Battlefield;
                                origin=List.of(ZoneType.Hand);
                            }
                            default->{
                                host=make(p,kind==2?'K':'C');
                                field=cards(p,kind==2?"":"SIM");
                                field.add(host);
                                field.addAll(cards(p,config));
                                sa=host.getTriggers().get(0).ensureAbility();
                                destination=ZoneType.Hand;
                                origin=List.of(ZoneType.Battlefield);
                                fetch=null;
                            }
                        }
                        if(kind==3)host.setTapped(true);
                        for(var c:field)c.setSickness(false);
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        if(fetch==null){
                            fetch=new CardCollection();
                            for(var c:field)if(kind==2||c.isLand())fetch.add(c);
                        }
                        sa.setActivatingPlayer(p);
                        out.printf("H %s %d %s %s ",mode,kind,config,held);
                        for(int seed=0;seed<4;seed++){
                            MyRandom.setRandom(new Random(seed));
                            var c=ChangeZoneAi.chooseCardToHiddenOriginChangeZone(destination,origin,sa,new CardCollection(fetch),p,p);
                            out.print(key(c));
                        }
                        out.println();
                    }
                }
                // Putting a card from hand onto the battlefield: the
                // ChangeType filter and the legend rule decide whether any
                // card in hand qualifies (Sneak Attack, a land putter).
                for(int which=0;which<2;which++)
                for(String held:List.of("-","S","2","G","GS","G2"))
                for(String extra:List.of("-","G"))
                for(int window:new int[]{0,2}){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    game.getPhaseHandler().devModeSet(WINDOWS[window],p,false,7);
                    var host=which==0
                        ?Card.fromPaperCard(new PaperCard(script("sneak_attack"),"TST",CardRarity.Common),p)
                        :make(p,'L');
                    var field=cards(p,"SIM"+extra);
                    field.add(host);
                    for(var c:field)c.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    p.getZone(ZoneType.Hand).setCards(cards(p,held));
                    p.getZone(ZoneType.Library).setCards(cards(p,"F2S5"));
                    q.getZone(ZoneType.Library).setCards(cards(q,"SSSS"));
                    var sa=host.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.ChangeZone).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    out.printf("A %s %d %s %s %d ",mode,which,held,extra,window);
                    for(int seed=0;seed<4;seed++){
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        out.print(SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay()?1:0);
                    }
                    out.println();
                }
                // Returning our own permanent without AILogic (Roaring
                // Primadox may bounce itself), and BounceOwnTrigger with
                // (First Responder) and without (Aviary Mechanic) a further
                // benefit after the return.
                for(char bouncer:new char[]{'P','R','V'})
                for(String config:List.of("-","1","5","15","X","X1","E")){
                    var game=game();
                    var p=game.getPlayers().get(0);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                    var host=make(p,bouncer);
                    var field=cards(p,"SIM");
                    field.add(host);
                    field.addAll(cards(p,config));
                    for(var c:field)c.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    var sa=host.getTriggers().get(0).ensureAbility();
                    sa.setActivatingPlayer(p);
                    var fetch=forge.game.card.CardLists.getValidCards(field,sa.getParam("ChangeType"),p,host,sa);
                    out.printf("B %s %c %s ",mode,bouncer,config);
                    for(int seed=0;seed<4;seed++){
                        MyRandom.setRandom(new Random(seed));
                        var c=ChangeZoneAi.chooseCardToHiddenOriginChangeZone(ZoneType.Hand,List.of(ZoneType.Battlefield),sa,new CardCollection(fetch),p,p);
                        out.print(key(c));
                    }
                    out.println();
                }
            }
        }
    }
}
