// SPDX-License-Identifier: GPL-3.0-or-later
// EffectAi.checkApiLogic for the BeginningOfOppTurn, KeepOppCreatsLandsTapped,
// ChainVeil, Burn, NonCastCreature, RedirectSpellDamageFromPlayer, NoGain,
// RestrictBlocking, PeaceTalks and NeedCreatures logics. The card scripts
// are read from the pinned checkout. Rows: card profile seed window own
// opponent stack opponentLife willing.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.card.Card;
import forge.game.card.CounterEnumType;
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

public class EffectReference extends ControlReference {
    static String res;

    static Card load(Player owner,String file)throws Exception{
        var lines=Files.readAllLines(Path.of(res,"cardsfolder",file));
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    static Card script(Player owner,String type,String ability){
        var lines=List.of("Name:Probe"+type,"ManaCost:1","Types:"+type,"A:"+ability,"Oracle:Test.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    // Lowercase letters are tapped: l land, a and b creatures with power 1 and 2.
    static List<Card> opposing(Player q,String group){
        var cards=new ArrayList<Card>();
        for(char k:group.toCharArray()){
            if(k=='-')continue;
            Card c=switch(k){
                case 'L','l'->LandReference.land(q,4);
                case 'a'->CurveReference.card(q,1);
                case 'b'->CurveReference.card(q,2);
                default->CurveReference.card(q,k-'0');
            };
            c.setSickness(false);
            if(Character.isLowerCase(k))c.setTapped(true);
            cards.add(c);
        }
        q.getZone(ZoneType.Battlefield).setCards(cards);
        return cards;
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for(String type:LandReference.names)CardType.Constant.BASIC_TYPES.add(type);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        var files=new LinkedHashMap<Character,String>();
        files.put('S',"s/silence.txt");
        files.put('E',"e/exhaustion.txt");
        files.put('V',"t/the_chain_veil.txt");
        files.put('K',"s/skullcrack.txt");
        files.put('M',"h/hallowed_moonlight.txt");
        files.put('A',"a/aegis_of_honor.txt");
        files.put('N',"r/roiling_vortex.txt");
        files.put('C',"w/war_cadence.txt");
        files.put('T',"p/peace_talks.txt");
        files.put('G',"g/gideon_ally_of_zendikar.txt");
        // AILogic$ Always on an anthem emblem, and Effects without AILogic.
        files.put('O',"s/sorin_lord_of_innistrad.txt");
        files.put('P',"m/misstep.txt");
        files.put('Q',"m/mana_vapors.txt");
        files.put('R',"r/ranger_captain_of_eos.txt");
        // Hallowed Moonlight with an empty library for its draw subability.
        files.put('H',"h/hallowed_moonlight.txt");
        var phases=List.of(PhaseType.UPKEEP,PhaseType.DRAW,PhaseType.MAIN1,
            PhaseType.COMBAT_DECLARE_ATTACKERS,PhaseType.MAIN2,PhaseType.END_OF_TURN);
        var all=List.of(0,1,2,3,4,5);
        var sorcery=List.of(2,4);
        try(var out=new PrintWriter(args[1])){
            for(var entry:files.entrySet()){
                char card=entry.getKey();
                List<Integer> windows=card=='E'||card=='T'||card=='G'||card=='O'||card=='P'||card=='Q'?sorcery:all;
                List<String> owns=switch(card){
                    case 'V'->List.of("-","W","1","W1");
                    case 'C'->List.of("-","1","12","123");
                    case 'G'->List.of("-","1","12","123","1234");
                    case 'O'->List.of("-","1","12","123");
                    default->List.of("-");
                };
                List<String> theirs=switch(card){
                    case 'E','P','Q'->List.of("-","L","l","lL","llL","lll","lllL","1","a","12","1l","al","ab","12LL","abll","ablL");
                    case 'K'->List.of("-","1");
                    case 'C'->List.of("-","1","12","a1","12L","123");
                    case 'T'->List.of("-","1","a","L");
                    default->List.of("-");
                };
                List<String> stacks=switch(card){
                    case 'M','A','N','H'->List.of("-","G","B","R");
                    default->List.of("-");
                };
                int[] lives=card=='K'?new int[]{3,20}:new int[]{20};
                for(String mode:List.of("Default","Cautious","Reckless","Experimental"))
                for(int seed:card=='T'?new int[]{0,1,2,3,7,4096,12345,99999}:new int[]{0,1,2,3})
                for(int window:windows)for(String own:owns)for(String opp:theirs)
                for(String stack:stacks)for(int life:lives){
                    profile=mode;
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Effect"));
                    game.setAge(GameStage.Play);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var active=window==0||window==1||window==5?q:p;
                    game.getPhaseHandler().devModeSet(phases.get(window),active,false,7);
                    q.setLife(life,null);
                    var mine=field(p,own);
                    for(var c:mine){
                        c.setSickness(false);
                        if(c.isPlaneswalker())c.setCounters(CounterEnumType.LOYALTY,5);
                    }
                    for(int i=0;i<4;i++)p.getZone(ZoneType.Battlefield).add(LandReference.land(p,3));
                    var library=new ArrayList<Card>();
                    if(card!='H')for(int i=0;i<10;i++)library.add(LandReference.land(p,4));
                    p.getZone(ZoneType.Library).setCards(library);
                    opposing(q,opp);
                    if(!stack.equals("-")){
                        var top=switch(stack.charAt(0)){
                            case 'G'->script(q,"Instant","SP$ GainLife | LifeAmount$ 4 | SpellDescription$ Gain.");
                            case 'B'->script(q,"Instant","SP$ DealDamage | ValidTgts$ Player | NumDmg$ 3 | SpellDescription$ Burn.");
                            default->script(q,"Sorcery","SP$ ChangeZone | Origin$ Graveyard | Destination$ Battlefield | ChangeType$ Creature | ChangeNum$ 1 | Hidden$ True | SpellDescription$ Return.");
                        };
                        var spell=top.getFirstSpellAbility();
                        spell.setActivatingPlayer(q);
                        if(stack.equals("B"))spell.getTargets().add(p);
                        game.getStack().add(spell);
                    }
                    var host=load(p,entry.getValue());
                    if(host.isPermanent()){
                        host.setSickness(false);
                        p.getZone(ZoneType.Battlefield).add(host);
                        if(host.isPlaneswalker())host.setCounters(CounterEnumType.LOYALTY,5);
                    }else{
                        p.getZone(ZoneType.Hand).setCards(List.of(host));
                    }
                    var effects=host.getAllSpellAbilities().stream()
                        .filter(a->a.getApi()==forge.game.ability.ApiType.Effect).toList();
                    var sa=effects.stream().filter(a->a.hasParam("AILogic")).findFirst().orElse(effects.get(0));
                    sa.setActivatingPlayer(p);
                    if(!sa.getRestrictions().canPlay(host,sa))throw new AssertionError(card+" "+window);
                    if(window==3){
                        var combat=new Combat(p);
                        for(var c:mine)if(c.isCreature())combat.addAttacker(c,q);
                        game.getPhaseHandler().setCombat(combat);
                    }
                    MyRandom.setRandom(new Random(seed));
                    boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    out.printf("%c %s %d %d %s %s %s %d %d%n",card,mode,seed,window,own,opp,stack,life,play?1:0);
                }
            }
        }
    }
}
