// SPDX-License-Identifier: GPL-3.0-or-later
// DamageDealAi and DamageAllAi: planeswalker targets, divided damage,
// ChoiceBurn charm modes, repeatable mass damage and self-damage that a
// creature reflects to a chosen player.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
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
import java.util.*;

public class DamageReference extends ControlReference {
    static String res;

    static Card load(Player p,String file){
        try{
            var lines=java.nio.file.Files.readAllLines(java.nio.file.Path.of(res,"cardsfolder",file.substring(0,1),file+".txt"));
            return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
        }catch(java.io.IOException e){
            throw new RuntimeException(e);
        }
    }

    static Card threat(Player p,int n){
        var lines=List.of("Name:Threat"+n,"ManaCost:"+n,"Types:Creature","PT:"+n+"/"+n,"Oracle:Threat.");
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }

    // Printed loyalty 3, a +1 and a -5 ultimate.
    static Card walker(Player p,int loyalty){
        var lines=List.of("Name:Probe Walker","ManaCost:4","Types:Planeswalker","Loyalty:3",
            "A:AB$ GainLife | Cost$ AddCounter<1/LOYALTY> | Planeswalker$ True | LifeAmount$ 1 | SpellDescription$ You gain 1 life.",
            "A:AB$ Draw | Cost$ SubCounter<5/LOYALTY> | Planeswalker$ True | Ultimate$ True | NumCards$ 3 | SpellDescription$ Draw three cards.",
            "Oracle:Test.");
        var card=Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
        card.setCounters(CounterEnumType.LOYALTY,loyalty);
        return card;
    }

    static String name(Card c,Player p){
        if(c.isPlaneswalker())return "W";
        if(c.getName().startsWith("Threat"))return "c"+c.getNetToughness();
        return c.getController()==p?"m":"x";
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for(String t:List.of("Forest","Swamp","Mountain"))CardType.Constant.BASIC_TYPES.add(t);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        var spells=List.of("lightning_bolt","forked_bolt","fireball","jeskai_charm","pestilence","stuffy_doll");
        var windows=List.of(PhaseType.MAIN1,PhaseType.COMBAT_DECLARE_ATTACKERS,PhaseType.MAIN2,PhaseType.END_OF_TURN);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int spell=0;spell<spells.size();spell++)
                for(String board:spell==3?List.of("-"):spell>3?List.of("-","1","3"):List.of("-","1","4","13","24","234"))
                for(int pw:spell==5?new int[]{0}:new int[]{0,2,4})
                for(int life:new int[]{20,7})
                for(int window=0;window<4;window++)
                for(int seed=0;seed<4;seed++){
                    var entries=List.of(registered("A"),registered("B"));
                    var rules=new GameRules(GameType.Constructed);
                    var game=new Game(entries,rules,new Match(rules,entries,"Damage"));
                    game.setAge(GameStage.Play);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    game.getPhaseHandler().devModeSet(windows.get(window),window%2==0?p:q,false,7);
                    q.setLife(life,null);
                    var lands=new ArrayList<Card>();
                    for(int i=0;i<4;i++)lands.add(LandReference.land(p,3));
                    lands.add(LandReference.land(p,2));
                    var host=load(p,spells.get(spell));
                    var hand=new ArrayList<Card>();
                    for(int i=0;i<3;i++)hand.add(LandReference.land(p,3));
                    var mine=new ArrayList<Card>(lands);
                    if(spell>=4){
                        host.setSickness(false);
                        if(spell==5)host.setChosenPlayer(q);
                        mine.add(host);
                    }else hand.add(0,host);
                    p.getZone(ZoneType.Hand).setCards(hand);
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    var theirs=new ArrayList<Card>();
                    for(char k:board.toCharArray())if(k!='-'){
                        var c=threat(q,k-'0');
                        c.setSickness(false);
                        theirs.add(c);
                    }
                    var attackers=new ArrayList<>(theirs);
                    if(pw>0)theirs.add(walker(q,pw));
                    q.getZone(ZoneType.Battlefield).setCards(theirs);
                    if(window==1){
                        var combat=new Combat(q);
                        game.getPhaseHandler().setCombat(combat);
                        for(var c:attackers)combat.addAttacker(c,p);
                    }
                    SpellAbility sa=spell==4||spell==5
                        ?host.getSpellAbilities().stream().filter(a->a.getApi()==forge.game.ability.ApiType.DamageAll||a.getApi()==forge.game.ability.ApiType.DealDamage).findFirst().get()
                        :host.getFirstSpellAbility();
                    sa.setActivatingPlayer(p);
                    sa.resetTargets();
                    MyRandom.setRandom(new Random(seed));
                    boolean play=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa).willingToPlay();
                    var tokens=new ArrayList<String>();
                    int x=0;
                    if(play){
                        SpellAbility t=sa;
                        if(spell==3){
                            var chosen=sa.getChosenList();
                            var labels=new ArrayList<String>();
                            for(var sub:chosen)labels.add(String.valueOf(sa.getAdditionalAbilityList("Choices").indexOf(sub)));
                            tokens.add("mode"+String.join("+",labels));
                            t=chosen.size()==1?chosen.get(0):sa;
                        }
                        x=t.getXManaCostPaid()==null?0:t.getXManaCostPaid();
                        for(var e:t.getTargets()){
                            String n=e instanceof Player who?(who==q?"P":"Y"):name((Card)e,p);
                            if(t.isDividedAsYouChoose())n+=":"+t.getDividedValue(e);
                            tokens.add(n);
                        }
                    }
                    out.printf("%s %d %s %d %d %d %d %d %d %s %d%n",mode,spell,board,pw,life,window,seed,play?1:0,x,
                        tokens.isEmpty()?"-":String.join(",",tokens),MyRandom.getRandom().nextInt(100));
                }
            }
        }
    }
}
