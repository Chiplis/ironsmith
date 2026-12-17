// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.card.Card;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

// TokenAi gaps (X amounts, Role tokens, tokens entering attacking,
// OnlyOnAlliedAttack) and ManifestBaseAi for a card chosen from hand.
public class TokenAiReference extends ControlReference {
    // Seed 4 makes the third and fifth draws about 0.92, past the 80%
    // TOKEN_GENERATION_ABILITY_CHANCE roll after one or two-draw previews.
    static final int[] SEEDS={0,1,2,3,4};

    static Card make(Player owner,List<String> lines){
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"CMM",CardRarity.Common),owner);
    }

    static List<Card> cards(Player owner,String group){
        var out=new ArrayList<Card>();
        for(char k:group.toCharArray()){
            if(k=='-')continue;
            if(k=='I'){
                out.add(make(owner,List.of("Name:ProbeI","ManaCost:2","Types:Instant","A:SP$ Draw | Cost$ 2 | SpellDescription$ Draw.","Oracle:Draw a card.")));
            }else{
                out.addAll(field(owner,String.valueOf(k)));
            }
        }
        owner.getZone(ZoneType.Battlefield).setCards(List.of());
        return out;
    }

    static void phase(Game game,int window,Player p,Player q){
        var steps=new PhaseType[]{PhaseType.MAIN1,PhaseType.COMBAT_DECLARE_ATTACKERS,PhaseType.MAIN2,PhaseType.END_OF_TURN};
        game.getPhaseHandler().devModeSet(steps[window],window<3?p:q,false,7);
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.ENCHANTMENT_TYPES.add("Role");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        var tokens=java.nio.file.Files.createTempDirectory("forge-tokens");
        tokens.toFile().deleteOnExit();
        for(String script:List.of("w_1_1_warrior","w_4_4_angel_flying","role_monster","role_cursed","g_1_1_saproling","w_1_1_soldier")){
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
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"TokenAi"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);

                // X tokens: the maximum payable X, declined at zero.
                var secure=make(p,List.of("Name:Secure","ManaCost:X G","Types:Instant",
                    "A:SP$ Token | Cost$ X G | TokenAmount$ X | TokenScript$ w_1_1_warrior | TokenOwner$ You | SpellDescription$ Create X tokens.",
                    "SVar:X:Count$xPaid","Oracle:Create X 1/1 white Warrior creature tokens."));
                for(int lands=1;lands<=5;lands++)for(int window=0;window<4;window++)for(int seed=0;seed<4;seed++){
                    field(q,"-");
                    field(p,"L".repeat(lands));
                    p.getZone(ZoneType.Hand).setCards(List.of(secure));
                    phase(game,window,p,q);
                    var sa=secure.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    sa.setXManaCostPaid(null);
                    MyRandom.setRandom(new Random(seed));
                    var d=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    Integer x=sa.getRootAbility().getXManaCostPaid();
                    out.printf("X %s %d %d %d %s %d%n",mode,lands,window,seed,d.willingToPlay()?"play":d.decision().name(),d.willingToPlay()&&x!=null?x:-1);
                }

                // Role tokens: a pump Role for our creature, a curse Role for theirs.
                for(String role:List.of("monster","cursed")){
                    var spell=make(p,List.of("Name:Role "+role,"ManaCost:1","Types:Sorcery",
                        "A:SP$ Token | Cost$ 1 | ValidTgts$ Creature | TgtPrompt$ Select target creature | TokenScript$ role_"+role+" | AttachedTo$ Targeted | SpellDescription$ Create a Role.",
                        "Oracle:Create a Role token attached to target creature."));
                    for(String mine:List.of("-","1","15","0"))for(String theirs:List.of("-","4","25"))
                    for(int window:new int[]{0,2})for(int seed:SEEDS){
                        var all=new ArrayList<Card>(field(p,mine));
                        all.addAll(field(q,theirs));
                        p.getZone(ZoneType.Hand).setCards(List.of(spell));
                        phase(game,window,p,q);
                        var sa=spell.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        var d=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        var t=sa.getTargets().getFirstTargetedCard();
                        out.printf("R %s %s %s %s %d %d %s %d%n",mode,role,mine,theirs,window,seed,
                            d.willingToPlay()?"play":d.decision().name(),t==null||!d.willingToPlay()?-1:all.indexOf(t));
                    }
                }

                // Non-Role targeted tokens: target player or opponent creates
                // a token, and a Flash Foliage token blocking target attacker.
                // Both tokens are in the CMM token set, so each preview draws
                // twice like the other fixtures (w_1_1_warrior draws once).
                for(String who:List.of("player","opponent")){
                    var spell=make(p,List.of("Name:Target "+who,"ManaCost:1","Types:Sorcery",
                        "A:SP$ Token | Cost$ 1 | ValidTgts$ "+(who.equals("player")?"Player":"Opponent")+" | TgtPrompt$ Select target | TokenScript$ w_1_1_soldier | TokenOwner$ TargetedPlayer | SpellDescription$ Token.",
                        "Oracle:Target "+who+" creates a 1/1 white Soldier creature token."));
                    for(int window:new int[]{0,2})for(int seed:SEEDS){
                        field(p,"-");
                        field(q,"-");
                        p.getZone(ZoneType.Hand).setCards(List.of(spell));
                        phase(game,window,p,q);
                        var sa=spell.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        var d=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        var t=sa.getTargets().getFirstTargetedPlayer();
                        out.printf("T %s %s %d %d %s %d%n",mode,who,window,seed,
                            d.willingToPlay()?"play":d.decision().name(),t==null||!d.willingToPlay()?-1:t==p?0:1);
                    }
                }
                var foliage=make(p,List.of("Name:Foliage","ManaCost:1","Types:Instant",
                    "A:SP$ Token | Cost$ 1 | ValidTgts$ Creature.attackingYou | TgtPrompt$ Select target creature attacking you | TokenScript$ g_1_1_saproling | TokenOwner$ You | TokenBlocking$ Targeted | SpellDescription$ Token.",
                    "Oracle:Create a 1/1 green Saproling creature token that's blocking target creature attacking you."));
                for(String attackers:List.of("1","2","12","D5","I1","3D","45"))for(int seed:SEEDS){
                    field(p,"-");
                    var all=field(q,attackers);
                    p.getZone(ZoneType.Hand).setCards(List.of(foliage));
                    game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_BLOCKERS,q,false,7);
                    var combat=new Combat(q);
                    game.getPhaseHandler().setCombat(combat);
                    for(var c:all)combat.addAttacker(c,p);
                    var sa=foliage.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    sa.resetTargets();
                    MyRandom.setRandom(new Random(seed));
                    var d=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    var t=sa.getTargets().getFirstTargetedCard();
                    out.printf("T %s foliage %s %d %s %d%n",mode,attackers,seed,
                        d.willingToPlay()?"play":d.decision().name(),t==null||!d.willingToPlay()?-1:all.indexOf(t));
                    game.getPhaseHandler().setCombat(null);
                }

                // Tokens entering attacking choose the defender of the source.
                var angel=AbilityFactory.getAbility("DB$ Token | TokenScript$ w_4_4_angel_flying | TokenTapped$ True | TokenAttacking$ True | SpellDescription$ Angel.",CurveReference.card(p,2));
                for(String theirs:List.of("-","4","W","4W","WP"))for(int host=0;host<3;host++){
                    var walkers=field(q,theirs).stream().filter(Card::isPlaneswalker).toList();
                    if(host>walkers.size())continue;
                    var geist=angel.getHostCard();
                    var token=make(p,List.of("Name:Angel","ManaCost:no cost","Types:Creature Angel","PT:4/4","K:Flying","Oracle:Flying"));
                    p.getZone(ZoneType.Battlefield).setCards(List.of(geist,token));
                    game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,p,false,7);
                    var combat=new Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    combat.addAttacker(geist,host==0?q:walkers.get(host-1));
                    angel.setActivatingPlayer(p);
                    var defs=new ArrayList<GameEntity>(combat.getDefenders());
                    var chosen=SpellApiToAi.Converter.get(angel).chooseSingleEntity(p,angel,defs,false,null,Map.of("Attacker",token));
                    out.printf("A %s %s %d %d%n",mode,theirs,host,defs.indexOf(chosen));
                    game.getPhaseHandler().setCombat(null);
                }

                // Najeela's optional token only accompanies an allied attack.
                for(int attacker=0;attacker<3;attacker++)for(int seed=0;seed<2;seed++){
                    var najeela=make(p,List.of("Name:Najeela","ManaCost:2 R","Types:Legendary Creature Human Warrior","PT:3/2","Oracle:Test."));
                    var warrior=make(attacker==2?q:p,List.of("Name:Warrior","ManaCost:1","Types:Creature Warrior","PT:1/1","Oracle:Test."));
                    p.getZone(ZoneType.Battlefield).setCards(attacker==2?List.of(najeela):List.of(najeela,warrior));
                    q.getZone(ZoneType.Battlefield).setCards(attacker==2?List.of(warrior):List.of());
                    game.getPhaseHandler().devModeSet(PhaseType.COMBAT_DECLARE_ATTACKERS,attacker==2?q:p,false,7);
                    if(attacker>0){
                        var combat=new Combat(attacker==2?q:p);
                        game.getPhaseHandler().setCombat(combat);
                        combat.addAttacker(warrior,attacker==2?p:q);
                    }
                    var sa=AbilityFactory.getAbility("DB$ Token | TokenScript$ w_1_1_warrior | TokenOwner$ TriggeredAttackerController | TokenTapped$ True | TokenAttacking$ True | AILogic$ OnlyOnAlliedAttack | SpellDescription$ Token.",najeela);
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    boolean play=SpellApiToAi.Converter.get(sa).doTrigger(p,sa,false);
                    out.printf("N %s %d %d %d%n",mode,attacker,seed,play?1:0);
                    game.getPhaseHandler().setCombat(null);
                }

                // Manifest a card chosen from hand (Scroll of Fate).
                for(String hand:List.of("-","I","L","2","L2","I5","B4","LE","0","WI"))
                for(int window=0;window<4;window++)for(int seed=0;seed<4;seed++){
                    field(q,"-");
                    var cards=cards(p,hand);
                    var scroll=make(p,List.of("Name:Scroll","ManaCost:3","Types:Artifact",
                        "A:AB$ Manifest | Cost$ T | Choices$ Card.YouCtrl | ChoiceZone$ Hand | SpellDescription$ Manifest a card from your hand.",
                        "Oracle:{T}: Manifest a card from your hand."));
                    p.getZone(ZoneType.Battlefield).setCards(List.of(scroll));
                    p.getZone(ZoneType.Hand).setCards(cards);
                    phase(game,window,p,q);
                    var sa=scroll.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.Manifest).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(seed));
                    var d=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    int pick=-1;
                    if(d.willingToPlay()){
                        var chosen=SpellApiToAi.Converter.get(sa).chooseSingleEntity(p,sa,new ArrayList<Card>(p.getCardsIn(ZoneType.Hand)),false,null,null);
                        pick=cards.indexOf(chosen);
                    }
                    out.printf("M %s %s %d %d %s %d%n",mode,hand,window,seed,d.willingToPlay()?"play":d.decision().name(),pick);
                }

                // An optional manifest choice declines when no card qualifies.
                for(String hand:List.of("-","I","L","2","L2","I5","B4","LE","0","WI")){
                    field(q,"-");
                    var cards=cards(p,hand);
                    var scroll=make(p,List.of("Name:Scroll","ManaCost:3","Types:Artifact",
                        "A:AB$ Manifest | Cost$ T | Choices$ Card.YouCtrl | ChoiceZone$ Hand | SpellDescription$ Manifest a card from your hand.",
                        "Oracle:{T}: Manifest a card from your hand."));
                    p.getZone(ZoneType.Battlefield).setCards(List.of(scroll));
                    p.getZone(ZoneType.Hand).setCards(cards);
                    phase(game,2,p,q);
                    var sa=scroll.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.Manifest).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    var chosen=SpellApiToAi.Converter.get(sa).chooseSingleEntity(p,sa,new ArrayList<Card>(p.getCardsIn(ZoneType.Hand)),true,null,null);
                    out.printf("O %s %s %d%n",mode,hand,chosen==null?-1:cards.indexOf(chosen));
                }
            }
        }
    }
}
