// SPDX-License-Identifier: GPL-3.0-or-later
// AnimateAi on manlands, targeted animation of artifacts and a granted
// attack trigger. Each row is a fresh game so AiCardMemory, predicted
// combat and activation counts never carry over between rows.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityUtils;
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

public class AnimateReference extends ControlReference {
    static final String[] SCRIPTS={"m/mutavault","c/celestial_colonnade","m/mishras_factory",
        "t/tough_cookie","k/karn_the_great_creator","l/launch_the_fleet"};

    static Card artifact(Player owner,char k){
        var lines=List.of("Name:Probe"+k,"Oracle:Test.","ManaCost:"+(k=='B'?1:7),"Types:Artifact");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for(String type:LandReference.names) CardType.Constant.BASIC_TYPES.add(type);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        var rulesOf=new ArrayList<CardRules>();
        for(String s:SCRIPTS){
            rulesOf.add(CardRules.fromScript(Files.readAllLines(Path.of(args[0],"cardsfolder",s+".txt"))));
        }
        var windows=List.of(PhaseType.MAIN1,PhaseType.COMBAT_BEGIN,PhaseType.COMBAT_DECLARE_ATTACKERS,PhaseType.MAIN2,PhaseType.END_OF_TURN);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int k=0;k<SCRIPTS.length;k++){
                    List<String> oursList=k<3?List.of("-"):k<5?List.of("-","B","A","BA"):List.of("-","2","24");
                    int states=k<3?4:1;
                    for(String theirs:List.of("-","1","2","4","11","24"))
                    for(String ours:oursList)
                    for(int state=0;state<states;state++)
                    for(int window=0;window<windows.size();window++)
                    for(int low=0;low<2;low++)
                    for(int seed=0;seed<4;seed++){
                        var entries=List.of(registered("A"),registered("B"));
                        var rules=new GameRules(GameType.Constructed);
                        var game=new Game(entries,rules,new Match(rules,entries,"Animate"));
                        var p=game.getPlayers().get(0);
                        var q=game.getPlayers().get(1);
                        p.setLife(low==1?5:20,null);
                        boolean opp=window==2||window==4;
                        game.getPhaseHandler().devModeSet(windows.get(window),opp?q:p,false,7);
                        var unit=Card.fromPaperCard(new PaperCard(rulesOf.get(k),"TST",CardRarity.Uncommon),p);
                        var field=new ArrayList<Card>();
                        var mine=new ArrayList<Card>();
                        if(k!=5)field.add(unit);
                        for(char c:ours.toCharArray()){
                            if(c=='-')continue;
                            var card=Character.isDigit(c)?CurveReference.card(p,c-'0'):artifact(p,c);
                            card.setSickness(false);
                            mine.add(card);
                        }
                        field.addAll(mine);
                        for(int i:new int[]{0,1,4,4,4,4})field.add(LandReference.land(p,i));
                        for(Card c:field)c.setSickness(false);
                        p.getZone(ZoneType.Battlefield).setCards(field);
                        if(k==5)p.getZone(ZoneType.Hand).setCards(List.of(unit));
                        if(k==4)unit.setCounters(CounterEnumType.LOYALTY,5);
                        var foes=new ArrayList<Card>();
                        for(char c:theirs.toCharArray()){
                            if(c=='-')continue;
                            var card=CurveReference.card(q,c-'0');
                            card.setSickness(false);
                            foes.add(card);
                        }
                        q.getZone(ZoneType.Battlefield).setCards(foes);
                        if(window==2){
                            var combat=new Combat(q);
                            game.getPhaseHandler().setCombat(combat);
                            for(Card c:foes)combat.addAttacker(c,p);
                        }
                        SpellAbility sa=unit.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.Animate).findFirst().get();
                        sa.setActivatingPlayer(p);
                        unit.setSickness(state==1);
                        if(state==3)AbilityUtils.resolve(sa);
                        unit.setTapped(state==2);
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        var choice=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        int target=-1;
                        if(choice.willingToPlay()&&sa.usesTargeting()&&sa.getTargets().getFirstTargetedCard()!=null){
                            target=mine.indexOf(sa.getTargets().getFirstTargetedCard());
                        }
                        out.printf("%s %d %s %s %d %d %d %d %d %d%n",mode,k,theirs,ours,state,window,low,seed,
                            choice.willingToPlay()?1:0,target);
                    }
                }
            }
        }
    }
}
