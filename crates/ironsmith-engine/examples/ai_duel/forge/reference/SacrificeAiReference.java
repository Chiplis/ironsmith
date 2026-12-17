// SPDX-License-Identifier: GPL-3.0-or-later
// SacrificeAi, SacrificeAllAi and DestroyAllAi decisions with Forge card
// scripts: casting sacrifice spells and sweepers, optional and mandatory
// sacrifice and sweeper triggers, Raiding Party, Minsc & Boo's Lethal
// logic, doSacOneEachLogic and Icy Prison's unless cost.
import forge.ai.*;
import forge.ai.ability.SacrificeAi;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.cost.Cost;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.player.PlayerCollection;
import forge.game.spellability.SpellAbility;
import forge.game.trigger.TriggerType;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;

public class SacrificeAiReference extends ControlReference {
    static String res;

    static Card load(Player p,String file)throws Exception{
        var lines=Files.readAllLines(Path.of(res,"cardsfolder",file.substring(0,1),file+".txt"));
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }

    static Card script(Player p,String... lines){
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(lines)),"TST",CardRarity.Common),p);
    }

    // The spells of the cast section, in the order of the Rust comparison.
    static Card spell(Player p,int k)throws Exception{
        return switch(k){
            case 0->load(p,"diabolic_edict");
            case 1->load(p,"innocent_blood");
            case 2->load(p,"lilianas_triumph");
            case 3->load(p,"barter_in_blood");
            case 4->load(p,"hellion_eruption");
            case 5->load(p,"wrath_of_god");
            case 6->script(p,"Name:Purge","ManaCost:2 B","Types:Sorcery",
                "A:SP$ Sacrifice | ValidTgts$ Player | SacValid$ Creature | Amount$ 3 | SpellDescription$ Target player sacrifices three creatures.",
                "Oracle:Target player sacrifices three creatures.");
            case 7->script(p,"Name:Tithe","ManaCost:X","Types:Sorcery",
                "A:SP$ Sacrifice | ValidTgts$ Player | SacValid$ Creature | Amount$ X | SpellDescription$ Target player sacrifices X creatures.",
                "SVar:X:Count$xPaid","Oracle:Target player sacrifices X creatures.");
            case 8->script(p,"Name:Offering","ManaCost:B","Types:Sorcery",
                "A:SP$ Sacrifice | SacValid$ Creature | SpellDescription$ Sacrifice a creature.",
                "Oracle:Sacrifice a creature.");
            case 9->load(p,"imperial_edict");
            default->throw new AssertionError(k);
        };
    }

    static void window(Game game,Player p,Player q,int w){
        game.getPhaseHandler().devModeSet(w==0?PhaseType.MAIN1:w==1?PhaseType.END_OF_TURN:PhaseType.MAIN2,w==1?q:p,false,7);
    }

    static int who(Player x,Player p,Player q){
        return x==null?0:x==p?1:x==q?2:3;
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        CardType.Constant.BASIC_TYPES.add("Plains");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        var theirs=List.of("-","1","I","4","1I","24I");
        var ours=List.of("-","1","D","5","15","11111","55555","11155");
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                profile=mode;
                var entries=List.of(registered("A"),registered("B"));
                var rules=new GameRules(GameType.Constructed);
                var game=new Game(entries,rules,new Match(rules,entries,"SacrificeAi"));
                game.setAge(GameStage.Play);
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                // C profile spell theirs ours window seed willing target x
                for(int k=0;k<10;k++)
                for(String a:theirs)for(String b:ours)
                for(int w=0;w<3;w++)for(int seed=0;seed<4;seed++){
                    field(q,a);
                    field(p,b+"LLL");
                    window(game,p,q,w);
                    var host=spell(p,k);
                    if(w==1&&host.isSorcery())host.setType(CardType.parse("Instant",false));
                    p.getZone(ZoneType.Hand).setCards(List.of(host));
                    var sa=host.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    sa.resetTargets();
                    MyRandom.setRandom(new Random(seed));
                    var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    int target=decision.willingToPlay()&&sa.usesTargeting()?who(sa.getTargets().getFirstTargetedPlayer(),p,q):0;
                    Integer x=sa.getXManaCostPaid();
                    out.printf("C %s %d %s %s %d %d %d %d %d%n",mode,k,a,b,w,seed,decision.willingToPlay()?1:0,target,x==null?-1:x);
                }
                // T profile card theirs ours window mandatory willing
                for(int k=0;k<3;k++)
                for(String a:theirs)for(String b:ours)
                for(int w=0;w<3;w++)for(int mandatory=0;mandatory<2;mandatory++){
                    field(q,a);
                    field(p,b+"LLL");
                    window(game,p,q,w);
                    var host=k==0?load(p,"fleshbag_marauder"):k==2?load(p,"wei_assassins"):script(p,"Name:Purifier","ManaCost:4 W","Types:Creature Angel","PT:4/4",
                        "T:Mode$ ChangesZone | Origin$ Any | Destination$ Battlefield | ValidCard$ Card.Self | Execute$ TrigDestroy | TriggerDescription$ When CARDNAME enters, destroy all creatures.",
                        "SVar:TrigDestroy:DB$ DestroyAll | ValidCards$ Creature","Oracle:When this creature enters, destroy all creatures.");
                    p.getZone(ZoneType.Hand).setCards(List.of(host));
                    var sa=host.getTriggers().stream().filter(t->t.getMode()==TriggerType.ChangesZone).findFirst().get().ensureAbility();
                    sa.setActivatingPlayer(p);
                    MyRandom.setRandom(new Random(0));
                    boolean yes=SpellApiToAi.Converter.get(sa).doTrigger(p,sa,mandatory==1);
                    out.printf("T %s %d %s %s %d %d %d%n",mode,k,a,b,w,mandatory,yes?1:0);
                }
                if(!mode.equals("Default"))continue;
                // R ourPlains ourWhite ourTapped theirPlains theirWhite theirOther willing
                var party=load(p,"raiding_party");
                SpellAbility destroy=null;
                for(var ab:party.getSpellAbilities())
                    for(SpellAbility s=ab;s!=null;s=s.getSubAbility())
                        if(s.getApi()==forge.game.ability.ApiType.DestroyAll)destroy=s;
                destroy.setActivatingPlayer(p);
                window(game,p,q,0);
                for(int pa=0;pa<3;pa++)for(int pw=0;pw<3;pw++)for(int pt=0;pt<2;pt++)
                for(int qa=0;qa<3;qa++)for(int qw=0;qw<3;qw++)for(int qo=0;qo<2;qo++){
                    var mine=new ArrayList<Card>();
                    mine.add(party);
                    for(int i=0;i<new int[]{0,1,3}[pa];i++)mine.add(script(p,"Name:Plains","ManaCost:no cost","Types:Basic Land Plains","Oracle:"));
                    for(int i=0;i<pw+pt;i++){
                        var knight=script(p,"Name:Knight","ManaCost:1 W","Types:Creature Knight","PT:2/2","Oracle:");
                        knight.setTapped(i>=pw);
                        mine.add(knight);
                    }
                    var others=new ArrayList<Card>();
                    for(int i=0;i<qa*2;i++)others.add(script(q,"Name:Plains","ManaCost:no cost","Types:Basic Land Plains","Oracle:"));
                    for(int i=0;i<qw;i++)others.add(script(q,"Name:Knight","ManaCost:1 W","Types:Creature Knight","PT:2/2","Oracle:"));
                    if(qo==1)others.add(CurveReference.card(q,4));
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    q.getZone(ZoneType.Battlefield).setCards(others);
                    MyRandom.setRandom(new Random(0));
                    boolean yes=SpellApiToAi.Converter.get(destroy).chkDrawback(p,destroy).willingToPlay();
                    out.printf("R %d %d %d %d %d %d %d%n",pa,pw,pt,qa,qw,qo,yes?1:0);
                }
                // L ours theirs life willing: Minsc & Boo's Lethal sacrifice
                var minsc=load(p,"minsc_boo_timeless_heroes");
                SpellAbility lethal=null;
                for(var ab:minsc.getSpellAbilities())if(ab.getApi()==forge.game.ability.ApiType.Sacrifice)lethal=ab;
                lethal.setActivatingPlayer(p);
                for(String b:List.of("-","1","5","15","51","D"))
                for(String a:List.of("-","4","I","1"))
                for(int life:new int[]{20,5,1}){
                    var mine=field(p,b);
                    mine.add(minsc);
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    field(q,a);
                    q.setLife(life,null);
                    boolean yes=SpellApiToAi.Converter.get(lethal).chkDrawback(p,lethal).willingToPlay();
                    out.printf("L %s %s %d %d%n",b,a,life,yes?1:0);
                }
                q.setLife(20,null);
                // E ours theirs: doSacOneEachLogic, the index of each chosen permanent
                var dragon=load(p,"vaevictis_asmadi_the_dire");
                var each=dragon.getTriggers().stream().filter(t->t.getMode()==TriggerType.Attacks).findFirst().get().ensureAbility();
                each.setActivatingPlayer(p);
                for(String b:List.of("-","1","5","15","L","1L","B","BL"))
                for(String a:List.of("-","1","4","14","L","4B","I")){
                    var mine=new ArrayList<Card>();
                    mine.add(dragon);
                    mine.addAll(field(p,b));
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    var others=field(q,a);
                    SacrificeAi.doSacOneEachLogic(p,each);
                    int own=-1,opp=-1;
                    for(var c:each.getTargets().getTargetCards()){
                        if(mine.contains(c))own=mine.indexOf(c);
                        if(others.contains(c))opp=others.indexOf(c);
                    }
                    out.printf("E %s %s %d %d%n",b,a,own,opp);
                }
                // U controller payers willing: Icy Prison's unless cost
                var prison=load(q,"icy_prison");
                for(int owner=0;owner<2;owner++)for(int payers=1;payers<=2;payers++){
                    var controller=owner==0?p:q;
                    prison.setOwner(controller);
                    prison.setController(controller,0);
                    var sa=prison.getTriggers().stream().filter(t->t.getMode()==TriggerType.Phase).findFirst().get().ensureAbility();
                    sa.setActivatingPlayer(controller);
                    var list=new PlayerCollection();
                    list.add(p);
                    if(payers==2)list.add(q);
                    var cost=new Cost(sa.getParam("UnlessCost"),true);
                    boolean yes=SpellApiToAi.Converter.get(sa).willPayUnlessCost(p,sa,cost,false,list);
                    out.printf("U %d %d %d%n",owner,payers,yes?1:0);
                }
            }
        }
    }
}
