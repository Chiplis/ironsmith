// SPDX-License-Identifier: GPL-3.0-or-later
// Probe name-gated branches inside Forge's ability handlers: FightAi's
// Savage Punch ferocious check, PermanentNoncreatureAi's opponent-only
// targets for Detention Sphere and Suspension Field, TokenAi's fabricate
// choice for Marionette Master and Cultivator of Blades, and
// ChangeZoneAi's Saheeli Rai preference for Felidar Guardian.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.*;
import forge.game.keyword.Keyword;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;

public class HandlerNameReference extends ManaOrderReference {
    // A real card script without the given SVar lines, which IronSmith
    // does not read from compiled effects.
    static Card real(Player owner,String file,String... svars){
        try{
            var lines=new ArrayList<>(Files.readAllLines(Path.of(res,"cardsfolder",file.substring(0,1),file+".txt")));
            for(String s:svars)lines.removeIf(l->l.startsWith("SVar:"+s+":"));
                        // Commander Masters supplies the Servo token of fabricate.
            return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"CMM",CardRarity.Common),owner);
        }catch(Exception e){throw new RuntimeException(e);}
    }

    static Game fresh(){
        return game();
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        for(String t:LandReference.names)CardType.Constant.BASIC_TYPES.add(t);
        CardType.Constant.CREATURE_TYPES.addAll(List.of("Human","Artificer","Elf","Cat","Beast","Servo"));
        CardType.Constant.WALKER_TYPES.add("Saheeli");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        var tokens=Files.createTempDirectory("forge-tokens");
        tokens.toFile().deleteOnExit();
        var servo="c_1_1_a_servo.txt";
        Files.copy(Path.of(args[0],"tokenscripts",servo),tokens.resolve(servo));
        tokens.resolve(servo).toFile().deleteOnExit();
        var edition=Files.createTempDirectory("forge-edition");
        edition.toFile().deleteOnExit();
        var set="Commander Masters.txt";
        Files.copy(Path.of(args[0],"editions",set),edition.resolve(set));
        edition.resolve(set).toFile().deleteOnExit();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),new forge.CardStorageReader(tokens.toString(),null,false),null,null,edition.toString(),path,path,path,"LATEST_ART_ALL_EDITIONS",false,true,false,false);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                for(int seed=0;seed<4;seed++){
                    // F rows: FightAi.canFight for Savage Punch with the +2/+2
                    // of PumpAi's NumAtt and NumDef. Ferocious holds when our
                    // creatures include one with power 4 or greater.
                    for(String a:List.of("-","1","2","3","4","5","21","32","24","15","D","I","3V"))
                    for(String b:List.of("-","1","2","4","5","D","I","45","23")){
                        var game=fresh();
                        var p=game.getPlayers().get(0);
                        var q=game.getPlayers().get(1);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,8);
                        var mine=FightReference.army(p,a);
                        var theirs=FightReference.army(q,b);
                        p.getZone(ZoneType.Battlefield).setCards(mine);
                        q.getZone(ZoneType.Battlefield).setCards(theirs);
                        var punch=real(p,"savage_punch");
                        p.getZone(ZoneType.Hand).setCards(List.of(punch));
                        var sa=punch.getFirstSpellAbility();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        boolean play=forge.ai.ability.FightAi.canFight(p,sa,2,2).willingToPlay();
                        out.printf("F %s %d %s %s %d %d%n",mode,seed,a,b,
                            play?mine.indexOf(sa.getTargets().getFirstTargetedCard()):-1,
                            play?theirs.indexOf(sa.getSubAbility().getTargets().getFirstTargetedCard()):-1);
                    }
                    // D rows: casting Detention Sphere (0) or Suspension
                    // Field (1) in our second main phase with two Plains and
                    // two Islands. Mine and theirs list nonland permanents:
                    // a digit is a vanilla N/N creature, A a 7-mana artifact.
                    for(int c=0;c<2;c++)
                    for(String a:List.of("-","1","4"))
                    for(String b:List.of("-","1","4","A","14")){
                        var game=fresh();
                        var p=game.getPlayers().get(0);
                        var q=game.getPlayers().get(1);
                        var mine=new ArrayList<Card>();
                        for(int i=0;i<4;i++)mine.add(LandReference.land(p,i/2));
                        var own=a.equals("-")?List.<Card>of():field(p,a);
                        mine.addAll(own);
                        var theirs=b.equals("-")?new ArrayList<Card>():field(q,b);
                        p.getZone(ZoneType.Battlefield).setCards(mine);
                        q.getZone(ZoneType.Battlefield).setCards(theirs);
                        for(Card t:theirs)t.setSickness(false);
                        var card=real(p,c==0?"detention_sphere":"suspension_field","PlayMain1");
                        p.getZone(ZoneType.Hand).setCards(List.of(card));
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN2,p,false,7);
                        SpellAbility sa=card.getSpellPermanent();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        out.printf("D %s %d %d %s %s %s%n",mode,seed,c,a,b,
                            decision.willingToPlay()?"cast":decision.decision().name());
                    }
                    // M rows: the fabricate choice of Marionette Master (0)
                    // and Cultivator of Blades (1), just entered in our first
                    // main phase, beside N one-mana artifacts and K vanilla
                    // 1/1 creatures. 1 means +1/+1 counters, 0 Servos.
                    for(int c=0;c<2;c++)
                    for(int arts=0;arts<=5;arts++)for(int units=0;units<=5;units+=(units<2?1:3)){
                        var game=fresh();
                        var p=game.getPlayers().get(0);
                        var q=game.getPlayers().get(1);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                        var host=real(p,c==0?"marionette_master":"cultivator_of_blades");
                        var mine=new ArrayList<Card>(List.of(host));
                        for(int i=0;i<arts;i++)mine.add(synth(p,"Trinket","1","Artifact"));
                        for(int i=0;i<units;i++)mine.add(CurveReference.card(p,1));
                        p.getZone(ZoneType.Battlefield).setCards(mine);
                        q.getZone(ZoneType.Battlefield).setCards(List.of());
                        SpellAbility fab=null;
                        for(var t:host.getTriggers()){
                            var s=t.ensureAbility();
                            if(s!=null&&s.isKeyword(Keyword.FABRICATE))fab=s;
                        }
                        fab.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        boolean counters=((forge.ai.ability.TokenAi)SpellApiToAi.Converter.get(fab)).willPayUnlessCost(p,fab,null,false,null);
                        out.printf("M %s %d %d %d %d %d%n",mode,seed,c,arts,units,counters?1:0);
                    }
                    // B rows: the target of Felidar Guardian's entry trigger
                    // in our first main phase. S is Saheeli Rai, W a plain
                    // planeswalker with 5 loyalty, 4 a vanilla 4/4 and B a
                    // one-mana artifact. The result indexes our permanents
                    // after Felidar Guardian; -1 declines.
                    for(String a:List.of("S","SB","4S","W","4","B","-","S4B")){
                        var game=fresh();
                        var p=game.getPlayers().get(0);
                        var q=game.getPlayers().get(1);
                        game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                        var felidar=real(p,"felidar_guardian");
                        var mine=new ArrayList<Card>();
                        for(char k:a.toCharArray()){
                            if(k=='S')mine.add(real(p,"saheeli_rai"));
                            else if(k=='-')continue;
                            else mine.addAll(field(p,String.valueOf(k)));
                        }
                        var all=new ArrayList<Card>(List.of(felidar));
                        all.addAll(mine);
                        p.getZone(ZoneType.Battlefield).setCards(all);
                        for(Card m:mine)if(m.isPlaneswalker())m.setCounters(CounterEnumType.LOYALTY,m.getName().equals("Saheeli Rai")?3:5);
                        q.getZone(ZoneType.Battlefield).setCards(List.of(CurveReference.card(q,2)));
                        var sa=felidar.getTriggers().get(0).ensureAbility();
                        sa.setActivatingPlayer(p);
                        MyRandom.setRandom(new Random(seed));
                        boolean will=SpellApiToAi.Converter.get(sa).doTriggerNoCostWithSubs(p,sa,false).willingToPlay();
                        out.printf("B %s %d %s %d%n",mode,seed,a,
                            will&&sa.getTargets().getFirstTargetedCard()!=null?mine.indexOf(sa.getTargets().getFirstTargetedCard()):-1);
                    }
                }
            }
        }
    }
}
