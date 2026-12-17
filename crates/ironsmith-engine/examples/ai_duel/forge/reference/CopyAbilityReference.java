// SPDX-License-Identifier: GPL-3.0-or-later
// CopySpellAbilityAi.checkApiLogic for copies of activated and triggered
// abilities (AILogic$ AlwaysCopyActivatedAbilities), the AINoCopy hint and
// PlayerControllerAi.chooseNumberForKeywordCost for AINoCasualtyPayment.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.keyword.Keyword;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.trigger.WrappedAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;

public class CopyAbilityReference extends ControlReference {
    static String res;
    static final List<String> PROFILES=List.of("Default","Cautious","Reckless","Experimental");

    static List<String> lines(String file)throws Exception{
        return Files.readAllLines(Path.of(res,"cardsfolder",file.substring(0,1),file+".txt"));
    }
    static Card card(Player p,List<String> lines){
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }
    // Vantress Visions is the adventure half of Virtue of Knowledge. Its
    // ability line is used unchanged on a plain instant.
    static Card visions(Player p)throws Exception{
        String ability=lines("virtue_of_knowledge_vantress_visions").stream()
            .filter(l->l.startsWith("A:SP$ CopySpellAbility")).findFirst().get();
        return card(p,List.of("Name:Vantress Visions","ManaCost:1 U","Types:Instant",ability,"Oracle:Test."));
    }
    // A colorless artifact enchantment satisfies every copier's source filter.
    static Card relic(Player p,boolean harmful){
        return card(p,List.of("Name:Relic","ManaCost:3","Types:Artifact Enchantment",
            "A:AB$ Draw | Cost$ 1 | NumCards$ 1 | SpellDescription$ Draw a card.",
            "T:Mode$ ChangesZone | Origin$ Any | Destination$ Battlefield | ValidCard$ Card.Self | Execute$ TrigEffect | TriggerDescription$ Trigger.",
            harmful?"SVar:TrigEffect:DB$ LoseLife | Defined$ Player.Opponent | LifeAmount$ 2"
                   :"SVar:TrigEffect:DB$ Draw | NumCards$ 1",
            "Oracle:Test."));
    }
    static Game game(String name){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,name));
        game.setAge(GameStage.Play);
        return game;
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        List<String> copiers=List.of("tawnos_urzas_apprentice","abstruse_archaic","vantress_visions","weaver_of_harmony");
        try(var out=new PrintWriter(args[1])){
            for(String mode:PROFILES){
                profile=mode;
                // A rows: copy an ability on top of the stack. Top 0 is our
                // activated ability, 1 our triggered ability, 2 an opposing
                // harmful trigger.
                for(int c=0;c<copiers.size();c++)for(int top=0;top<3;top++)for(int seed=0;seed<4;seed++){
                    var game=game("CopyAbility");
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                    var copier=c==2?visions(p):card(p,lines(copiers.get(c)));
                    var mine=relic(p,false);
                    var theirs=relic(q,true);
                    p.getZone(ZoneType.Battlefield).setCards(c==2?List.of(mine):List.of(copier,mine));
                    if(c==2)p.getZone(ZoneType.Hand).setCards(List.of(copier));
                    q.getZone(ZoneType.Battlefield).setCards(List.of(theirs));
                    copier.setSickness(false);
                    SpellAbility ability;
                    if(top==0){
                        ability=mine.getSpellAbilities().stream().filter(SpellAbility::isActivatedAbility).findFirst().get();
                        ability.setActivatingPlayer(p);
                    }else{
                        var host=top==1?mine:theirs;
                        var who=top==1?p:q;
                        var trigger=host.getTriggers().iterator().next();
                        var body=trigger.ensureAbility();
                        body.setActivatingPlayer(who);
                        ability=new WrappedAbility(trigger,body,who);
                        ability.setActivatingPlayer(who);
                    }
                    game.getStack().add(ability);
                    if(game.getStack().isEmpty())throw new AssertionError("stack");
                    var sa=copier.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.CopySpellAbility).findFirst().get();
                    sa.setActivatingPlayer(p);
                    sa.resetTargets();
                    MyRandom.setRandom(new Random(seed));
                    var answer=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    out.printf("A %s %d %d %d %s%n",mode,c,top,seed,answer.willingToPlay()?"copy":answer.decision().name());
                }
                // C rows: copy a spell whose value depends on the mana spent
                // to cast it (AINoCopy), a plain draw spell of the same cost, and a
                // spell that checks mana spent only in a sub-ability.
                List<String> spells=List.of("memory_deluge","dawnglow_infusion","draw","sub_mana_spent","graven_lore");
                for(int s=0;s<spells.size();s++)for(int which=0;which<2;which++)for(int seed=0;seed<4;seed++){
                    var game=game("CopySpell");
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var caster=which==0?p:q;
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN2,caster,false,8);
                    p.getZone(ZoneType.Library).setCards(StrategyReference.creatures(p,20));
                    q.getZone(ZoneType.Library).setCards(StrategyReference.creatures(q,20));
                    var response=CopyReference.spell(p,"Reply",2,5);
                    p.getZone(ZoneType.Hand).setCards(List.of(response));
                    var sa=response.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    // The sub-ability spell is the draw spell plus a life gain that
                    // checks mana spent, as Seed Spark and Dryad's Caress do.
                    var host=s==2?CopyReference.spell(caster,"Spell",4,0)
                        :s==3?card(caster,List.of("Name:Verdant Study","ManaCost:4","Types:Instant",
                            "A:SP$ Draw | NumCards$ 2 | SubAbility$ DBGainLife | SpellDescription$ Draw two cards.",
                            "SVar:DBGainLife:DB$ GainLife | LifeAmount$ 2 | ConditionManaSpent$ G | SpellDescription$ If {G} was spent to cast this spell, you gain 2 life.",
                            "Oracle:Draw two cards. If {G} was spent to cast this spell, you gain 2 life."))
                        :card(caster,lines(spells.get(s)));
                    var top=host.getFirstSpellAbility();
                    top.setActivatingPlayer(caster);
                    game.getStack().add(top);
                    sa.resetTargets();
                    MyRandom.setRandom(new Random(seed));
                    var answer=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    out.printf("C %s %d %d %d %s%n",mode,s,which,seed,answer.willingToPlay()?"copy":answer.decision().name());
                }
                // K rows: casualty payment for Grisly Sigil with a creature to
                // sacrifice (AINoCasualtyPayment).
                for(int seed=0;seed<4;seed++){
                    var game=game("Casualty");
                    var p=game.getPlayers().get(0);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,6);
                    field(p,"3L");
                    var sigil=card(p,lines("grisly_sigil"));
                    p.getZone(ZoneType.Hand).setCards(List.of(sigil));
                    var sa=sigil.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    var keyword=sigil.getKeywords().stream().filter(k->k.getKeyword()==Keyword.CASUALTY).findFirst().get();
                    MyRandom.setRandom(new Random(seed));
                    int n=((PlayerControllerAi)p.getController()).chooseNumberForKeywordCost(sa,
                        new forge.game.cost.Cost("Sac<1/Creature.powerGE1/creature with power 1 or greater>",false),keyword,"",1);
                    out.printf("K %s %d %d%n",mode,seed,n);
                }
            }
        }
    }
}
