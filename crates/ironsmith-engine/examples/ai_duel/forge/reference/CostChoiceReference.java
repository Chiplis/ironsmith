// SPDX-License-Identifier: GPL-3.0-or-later
// AiCostDecision typed cost choices (tap, untap, return, exile, put into the
// library, reveal, remove counters) and PlayerControllerAi.chooseCardsForSplice
// on synthetic boards. Rows record the chosen objects by board index.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.*;
import forge.game.cost.*;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class CostChoiceReference extends ControlReference {
    static Card scripted(Player owner,String... lines){
        var all=new ArrayList<>(List.of(lines));
        all.add("Oracle:Test.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(all),"TST",CardRarity.Common),owner);
    }

    static SpellAbility ability(Card host){
        var sa=host.getSpellAbilities().stream().filter(SpellAbility::isActivatedAbility).findFirst().get();
        sa.setActivatingPlayer(host.getController());
        return sa;
    }

    static PaymentDecision decide(Player p,SpellAbility sa,Class<?> kind){
        var dm=new AiCostDecision(p,sa,false);
        for(CostPart part:sa.getPayCosts().getCostParts()){
            if(kind.isInstance(part))return part.accept(dm);
        }
        throw new AssertionError(kind);
    }

    // Each unit is power, toughness and state: n untapped, s summoning sick, t tapped.
    static String units(Random rng,int n,String states){
        var b=new StringBuilder();
        for(int i=0;i<n;i++){
            b.append(rng.nextInt(5)).append(1+rng.nextInt(4)).append(states.charAt(rng.nextInt(states.length())));
        }
        return b.toString();
    }

    static List<Card> build(Player p,String code){
        var cards=new ArrayList<Card>();
        for(int i=0;i+2<code.length();i+=3){
            var c=fixture(p,false,code.charAt(i)-'0',code.charAt(i+1)-'0',"");
            char s=code.charAt(i+2);
            c.setSickness(s=='s');
            c.setTapped(s=='t');
            cards.add(c);
        }
        return cards;
    }

    static String chosen(PaymentDecision d,List<Card> board){
        if(d==null||d.cards.isEmpty())return "-";
        var b=new StringBuilder();
        for(var c:d.cards)b.append(board.indexOf(c)).append(',');
        return b.substring(0,b.length()-1);
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.ARTIFACT_TYPES.add("Vehicle");
        CardType.Constant.BASIC_TYPES.add("Forest");
        CardType.Constant.BASIC_TYPES.add("Mountain");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"CostChoice"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,5);
                if(mode.equals("Default"))typed(out,p);
                for(int seed=0;seed<4;seed++)splice(out,mode,seed,p,q);
            }
        }
    }

    static void typed(PrintWriter out,Player p){
        var rng=new Random(91);
        var vehicle=scripted(p,"Name:Vehicle","ManaCost:3","Types:Artifact Vehicle","PT:4/4","K:Crew:3");
        var crew=vehicle.getSpellAbilities().stream().filter(SpellAbility::isCrew).findFirst().get();
        crew.setActivatingPlayer(p);
        for(int i=0;i<160;i++){
            String code=units(rng,1+rng.nextInt(5),"nnst");
            var board=build(p,code);
            var field=new ArrayList<Card>(board);
            field.add(vehicle);
            p.getZone(ZoneType.Battlefield).setCards(field);
            out.printf("crew %s %s%n",code,chosen(decide(p,crew,CostTapType.class),board));
        }
        for(int n=1;n<=2;n++){
            var drum=scripted(p,"Name:Drum","ManaCost:1","Types:Artifact",
                "A:AB$ GainLife | Cost$ 1 tapXType<"+n+"/Creature> | LifeAmount$ 1 | SpellDescription$ Gain.");
            var untap=scripted(p,"Name:Untapper","ManaCost:1","Types:Artifact",
                "A:AB$ GainLife | Cost$ 1 untapYType<"+n+"/Creature> | LifeAmount$ 1 | SpellDescription$ Gain.");
            var ret=scripted(p,"Name:Meloku","ManaCost:1","Types:Artifact",
                "A:AB$ GainLife | Cost$ 1 Return<"+n+"/Creature> | LifeAmount$ 1 | SpellDescription$ Gain.");
            for(int i=0;i<60;i++){
                String code=units(rng,1+rng.nextInt(5),"nnst");
                var board=build(p,code);
                for(var host:List.of(drum,untap,ret)){
                    var field=new ArrayList<Card>(board);
                    field.add(host);
                    p.getZone(ZoneType.Battlefield).setCards(field);
                    var kind=host==drum?CostTapType.class:host==untap?CostUntapType.class:CostReturn.class;
                    String tag=host==drum?"tap":host==untap?"untap":"return";
                    out.printf("%s %d %s %s%n",tag,n,code,chosen(decide(p,ability(host),kind),board));
                }
            }
        }
        var exiler=scripted(p,"Name:Exiler","ManaCost:1","Types:Artifact",
            "A:AB$ GainLife | Cost$ 1 ExileFromGrave<1/Creature> | LifeAmount$ 1 | SpellDescription$ Gain.");
        var tucker=scripted(p,"Name:Tucker","ManaCost:1","Types:Artifact",
            "A:AB$ GainLife | Cost$ 1 PutCardToLibFromHand<1/0/Card> | LifeAmount$ 1 | SpellDescription$ Gain.");
        var revealer=scripted(p,"Name:Revealer","ManaCost:1","Types:Artifact",
            "A:AB$ GainLife | Cost$ 1 Reveal<1/Creature> | LifeAmount$ 1 | SpellDescription$ Gain.");
        for(int i=0;i<80;i++){
            String code=units(rng,1+rng.nextInt(5),"n");
            var cards=build(p,code);
            int lands=rng.nextInt(4);
            for(var host:List.of(exiler,tucker,revealer)){
                var field=new ArrayList<Card>();
                for(int l=0;l<lands;l++)field.add(LandReference.land(p,4));
                field.add(host);
                p.getZone(ZoneType.Battlefield).setCards(field);
                p.getZone(ZoneType.Graveyard).setCards(host==exiler?cards:List.of());
                p.getZone(ZoneType.Hand).setCards(host==exiler?List.of():cards);
                var kind=host==exiler?CostExile.class:host==tucker?CostPutCardToLib.class:CostReveal.class;
                String tag=host==exiler?"exile":host==tucker?"tuck":"reveal";
                out.printf("%s %d %s %s%n",tag,lands,code,chosen(decide(p,ability(host),kind),cards));
            }
        }
        p.getZone(ZoneType.Graveyard).setCards(List.of());
        p.getZone(ZoneType.Hand).setCards(List.of());
        // Counter removal. Each unit: power, toughness, keyword (n none,
        // p persist, u undying), then +1/+1 count and a second counter kind
        // (m -1/-1, v vigilance, f flying, t training, a awakening, x none)
        // with its count.
        var hosts=new LinkedHashMap<String,Card>();
        hosts.put("tayam",scripted(p,"Name:Tayam","ManaCost:1 W B G","Types:Legendary Creature Nightmare Beast","PT:3/3",
            "K:ETBReplacement:Other:AddExtraCounter:Mandatory:Battlefield:Creature.Other+YouCtrl",
            "SVar:AddExtraCounter:DB$ PutCounter | ETB$ True | Defined$ ReplacedCard | CounterType$ Vigilance | CounterNum$ 1 | SpellDescription$ Each other creature you control enters with an additional vigilance counter on it.",
            "A:AB$ Mill | Cost$ 3 RemoveAnyCounter<3/Any/Creature.YouCtrl/among creatures you control> | NumCards$ 3 | Defined$ You | SpellDescription$ Mill three cards.",
            "SVar:AIRemoveCounterCostPriority:Vigilance"));
        hosts.put("conduit",scripted(p,"Name:Power Conduit","ManaCost:2","Types:Artifact",
            "A:AB$ Charm | Cost$ T RemoveAnyCounter<1/Any/Permanent.YouCtrl/a permanent you control> | Choices$ ConduitCharge,ConduitP1P1 | Defined$ You",
            "SVar:ConduitCharge:DB$ PutCounter | ValidTgts$ Artifact | CounterType$ CHARGE | CounterNum$ 1 | SpellDescription$ Put a charge counter on target artifact.",
            "SVar:ConduitP1P1:DB$ PutCounter | ValidTgts$ Creature | CounterType$ P1P1 | CounterNum$ 1 | SpellDescription$ Put a +1/+1 counter on target creature.",
            "SVar:AIRemoveCounterCostPriority:ANY"));
        // Hexavus's self-pump carries no priority hint.
        hosts.put("hexavus",scripted(p,"Name:Hexavus","ManaCost:6","Types:Artifact Creature Construct","PT:2/2",
            "A:AB$ PutCounter | Cost$ 1 RemoveAnyCounter<1/Any/Creature.YouCtrl+Other/another creature you control> | Defined$ Self | CounterType$ P1P1 | CounterNum$ 1 | SpellDescription$ Put a +1/+1 counter on CARDNAME."));
        hosts.put("plain",scripted(p,"Name:Plain","ManaCost:2","Types:Artifact",
            "A:AB$ GainLife | Cost$ 2 RemoveAnyCounter<2/Any/Creature.YouCtrl/among creatures you control> | LifeAmount$ 2 | SpellDescription$ Gain."));
        hosts.put("typed",scripted(p,"Name:Typed","ManaCost:2","Types:Artifact",
            "A:AB$ GainLife | Cost$ 2 RemoveAnyCounter<2/P1P1/Creature.YouCtrl/among creatures you control> | LifeAmount$ 2 | SpellDescription$ Gain."));
        hosts.put("single",scripted(p,"Name:Single","ManaCost:2","Types:Artifact",
            "A:AB$ GainLife | Cost$ 1 SubCounter<1/P1P1/Creature.YouCtrl/a creature you control> | LifeAmount$ 1 | SpellDescription$ Gain."));
        for(int i=0;i<120;i++){
            int n=1+rng.nextInt(4);
            var code=new StringBuilder();
            for(int k=0;k<n;k++){
                code.append(1+rng.nextInt(3)).append(2+rng.nextInt(3)).append("npu".charAt(rng.nextInt(3)))
                    .append(rng.nextInt(3)).append("mvftax".charAt(rng.nextInt(6))).append(1+rng.nextInt(2));
            }
            for(var e:hosts.entrySet()){
                var board=new ArrayList<Card>();
                for(int k=0;k<code.length();k+=6){
                    char key=code.charAt(k+2);
                    var c=fixture(p,false,code.charAt(k)-'0',code.charAt(k+1)-'0',key=='p'?"Persist":key=='u'?"Undying":"");
                    int plus=code.charAt(k+3)-'0';
                    var counters=new HashMap<CounterType,Integer>();
                    if(plus>0)counters.put(CounterEnumType.P1P1,plus);
                    char kind=code.charAt(k+4);
                    int count=code.charAt(k+5)-'0';
                    if(kind=='m')counters.put(CounterEnumType.M1M1,count);
                    if(kind=='v')counters.put(CounterType.getType("Vigilance"),count);
                    if(kind=='f')counters.put(CounterType.getType("Flying"),count);
                    if(kind=='t')counters.put(CounterEnumType.TRAINING,count);
                    if(kind=='a')counters.put(CounterEnumType.AWAKENING,count);
                    // The map form also creates the keyword counter statics.
                    c.setCounters(counters);
                    board.add(c);
                }
                var host=e.getValue();
                var field=new ArrayList<Card>(board);
                field.add(host);
                p.getZone(ZoneType.Battlefield).setCards(field);
                // Keyword counters grant their keywords.
                p.getGame().getAction().checkStaticAbilities();
                var sa=ability(host);
                var kind=e.getKey().equals("single")?CostRemoveCounter.class:CostRemoveAnyCounter.class;
                var d=decide(p,sa,kind);
                var rows=new ArrayList<String>();
                if(d!=null){
                    for(var cell:d.counterTable.cellSet()){
                        for(var m:cell.getValue().entrySet()){
                            rows.add(board.indexOf((Card)cell.getColumnKey())+":"+m.getKey().toString().replace("/","").replace("+","p").replace("-","m")+":"+m.getValue());
                        }
                    }
                }
                Collections.sort(rows);
                out.printf("counter %s %s %s%n",e.getKey(),code,rows.isEmpty()?"-":String.join(",",rows));
            }
        }
        p.getZone(ZoneType.Battlefield).setCards(List.of());
    }

    // Splice onto Arcane: an Arcane spell in hand with Desperate Ritual,
    // Glacial Ray and a four-mana splice card, 2 to 5 Mountains and a
    // library of 20 Forests.
    static void splice(PrintWriter out,String mode,int seed,Player p,Player q){
        for(int lands=2;lands<=5;lands++)
        for(int spell=0;spell<2;spell++)
        for(int mask=1;mask<8;mask++){
            var cast=spell==0
                ?scripted(p,"Name:Ray","ManaCost:1 R","Types:Instant Arcane",
                    "A:SP$ DealDamage | ValidTgts$ Any | NumDmg$ 2 | SpellDescription$ Ray deals 2 damage to any target.")
                :scripted(p,"Name:Lore","ManaCost:2 R","Types:Sorcery Arcane",
                    "A:SP$ Draw | Defined$ You | NumCards$ 1 | SpellDescription$ Draw a card.");
            var options=List.of(
                scripted(p,"Name:Desperate Ritual","ManaCost:1 R","Types:Instant Arcane","K:Splice:Arcane:1 R",
                    "A:SP$ Mana | Produced$ R | Amount$ 3 | AILogic$ ManaRitual | AINoRecursiveCheck$ True | SpellDescription$ Add {R}{R}{R}."),
                scripted(p,"Name:Glacial Ray","ManaCost:1 R","Types:Instant Arcane","K:Splice:Arcane:1 R",
                    "A:SP$ DealDamage | ValidTgts$ Any | NumDmg$ 2 | SpellDescription$ Glacial Ray deals 2 damage to any target."),
                scripted(p,"Name:Heavy Ray","ManaCost:3 R","Types:Instant Arcane","K:Splice:Arcane:2 R",
                    "A:SP$ DealDamage | ValidTgts$ Any | NumDmg$ 4 | SpellDescription$ Heavy Ray deals 4 damage to any target."));
            var hand=new ArrayList<Card>();
            hand.add(cast);
            var offered=new ArrayList<Card>();
            for(int k=0;k<3;k++)if((mask>>k&1)!=0){hand.add(options.get(k));offered.add(options.get(k));}
            p.getZone(ZoneType.Hand).setCards(hand);
            var field=new ArrayList<Card>();
            for(int l=0;l<lands;l++)field.add(LandReference.land(p,3));
            p.getZone(ZoneType.Battlefield).setCards(field);
            var library=new ArrayList<Card>();
            for(int l=0;l<20;l++)library.add(LandReference.land(p,4));
            p.getZone(ZoneType.Library).setCards(library);
            var foe=fixture(q,false,2,2,"");
            q.getZone(ZoneType.Battlefield).setCards(List.of(foe));
            q.setLife(20,null);
            var sa=cast.getFirstSpellAbility();
            sa.setActivatingPlayer(p);
            MyRandom.setRandom(new Random(seed));
            var chosen=((PlayerControllerAi)p.getController()).chooseCardsForSplice(sa,new ArrayList<>(offered));
            var b=new StringBuilder();
            for(var c:chosen)b.append(options.indexOf(c));
            out.printf("splice %s %d %d %d %d %s%n",mode,seed,lands,spell,mask,b.isEmpty()?"-":b);
        }
    }
}
