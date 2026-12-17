// SPDX-License-Identifier: GPL-3.0-or-later
// FlipACoinAi (Bangchuckers, KillOrcs, PhaseOut), RollDiceAi (Combat),
// RepeatAi.confirmAction for Delina, BidLifeAi with confirmBidAction, and
// the Min, Max, Random and pay-any-amount number choices of AiController
// and PlayerControllerAi, on synthetic boards with Forge card scripts.
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.ability.AbilityFactory;
import forge.game.ability.ApiType;
import forge.game.card.Card;
import forge.game.card.CounterEnumType;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.player.PlayerActionConfirmMode;
import forge.game.spellability.SpellAbility;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;

public class ChanceNumberReference extends ControlReference {
    static String res;
    static final List<String> PROFILES=List.of("Default","Cautious","Reckless","Experimental");

    static Card script(Player p,String file)throws Exception{
        var lines=Files.readAllLines(Path.of(res,"cardsfolder",file.substring(0,1),file+".txt"));
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),p);
    }

    static Card synthetic(Player p,String... lines){
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(List.of(lines)),"TST",CardRarity.Common),p);
    }

    // 2: a 2/2 Threat, 4: a 4/4 Threat, o: a 2/2 Orc.
    static List<Card> foes(Player q,String group){
        var out=new ArrayList<Card>();
        for(char k:group.toCharArray()){
            if(k=='-')continue;
            var c=k=='o'?synthetic(q,"Name:Orc","ManaCost:2","Types:Creature Orc","PT:2/2","Oracle:"):CurveReference.card(q,k-'0');
            c.setSickness(false);
            out.add(c);
        }
        return out;
    }

    static Game game(String name){
        var entries=List.of(registered("A"),registered("B"));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,name));
        game.setAge(GameStage.Play);
        return game;
    }

    static Card removal(Player owner,Card target){
        var spell=synthetic(owner,"Name:Removal","ManaCost:1 B","Types:Instant","A:SP$ Destroy | ValidTgts$ Creature | SpellDescription$ Destroy target creature.","Oracle:Destroy target creature.");
        var kill=spell.getFirstSpellAbility();
        kill.setActivatingPlayer(owner);
        kill.getTargets().add(target);
        owner.getGame().getStack().add(kill);
        return spell;
    }

    static void burn(Player owner,Card target){
        var spell=synthetic(owner,"Name:Burn","ManaCost:R","Types:Instant","A:SP$ DealDamage | ValidTgts$ Any | NumDmg$ 2 | SpellDescription$ Burn deals 2 damage to any target.","Oracle:Burn deals 2 damage to any target.");
        var shock=spell.getFirstSpellAbility();
        shock.setActivatingPlayer(owner);
        shock.getTargets().add(target);
        owner.getGame().getStack().add(shock);
    }

    static String target(SpellAbility sa,List<Card> all,Player q){
        var t=sa.getTargets();
        if(t.getFirstTargetedPlayer()!=null)return t.getFirstTargetedPlayer()==q?"Q":"P";
        if(t.getFirstTargetedCard()!=null)return String.valueOf(all.indexOf(t.getFirstTargetedCard()));
        if(t.getFirstTargetedSpell()!=null)return "S";
        return "-";
    }

    public static void main(String[] args)throws Exception{
        res=args[0];
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        CardType.Constant.WALKER_TYPES.add("Dicer");
        CardType.Constant.CREATURE_TYPES.addAll(List.of("Orc","Goblin","Warrior","Efreet","Elf","Shaman","Hellion","Shapeshifter"));
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            // F rows: activations. Windows: 0 the opponent's end step, 1 our
            // end step, 2 our declare blockers with the host attacking
            // unblocked, 3 the same with the host blocked by the first
            // opposing creature, 4 the opponent's declare blockers with the
            // host blocking their first creature, 5 the opponent's main
            // phase with their Removal targeting the host on the stack, 6
            // the same with their Burn dealing 2 damage to the host, 7 our
            // first main phase, 8 our second main phase. Noncreature hosts
            // (RollDiceAi's cost gate: M mana, K {T}, S sacrifice only, D a
            // +1 d20 loyalty roll, Z a 0 d6 loyalty roll) use 0, 1, 7, 8.
            for(String mode:PROFILES)
            for(char card:"BOEGMKSDZ".toCharArray())
            for(String theirs:List.of("-","2","o","2o"))
            for(int window=0;window<9;window++)
            for(int life:new int[]{5,20}){
                boolean creature="BOEG".indexOf(card)>=0;
                if(creature?window>6:(window>1&&window<7))continue;
                profile=mode;
                var game=game("Chance");
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                p.setLife(life,null);
                q.setLife(life,null);
                var host=switch(card){
                    case 'B' -> script(p,"goblin_bangchuckers");
                    case 'O' -> script(p,"orcish_captain");
                    case 'E' -> script(p,"frenetic_efreet");
                    case 'G' -> script(p,"ground_pounder");
                    case 'D' -> synthetic(p,"Name:Dicer","ManaCost:3","Types:Planeswalker Dicer","Loyalty:3",
                        "A:AB$ RollDice | Cost$ AddCounter<1/LOYALTY> | Sides$ 20 | ResultSubAbilities$ 1-11:DBGain,12-20:DBDraw | Planeswalker$ True | SpellDescription$ Roll a d20.",
                        "SVar:DBDraw:DB$ Draw","SVar:DBGain:DB$ GainLife | LifeAmount$ 1","Oracle:");
                    case 'Z' -> synthetic(p,"Name:Dicer","ManaCost:3","Types:Planeswalker Dicer","Loyalty:3",
                        "A:AB$ RollDice | Cost$ AddCounter<0/LOYALTY> | ResultSubAbilities$ 1-3:DBGain,4-6:DBDraw | Planeswalker$ True | SpellDescription$ Roll a six-sided die.",
                        "SVar:DBDraw:DB$ Draw","SVar:DBGain:DB$ GainLife | LifeAmount$ 1","Oracle:");
                    default -> synthetic(p,"Name:Dice Idol","ManaCost:2","Types:Artifact",
                        "A:AB$ RollDice | Cost$ "+(card=='M'?"2":card=='K'?"T":"Sac<1/CARDNAME>")+" | Sides$ 20 | ResultSubAbilities$ 1-9:DBGain,10-20:DBDraw | SpellDescription$ Roll a d20.",
                        "SVar:DBDraw:DB$ Draw","SVar:DBGain:DB$ GainLife | LifeAmount$ 1","Oracle:");
                };
                if(host.isPlaneswalker())host.setCounters(CounterEnumType.LOYALTY,3);
                host.setSickness(false);
                var mine=new ArrayList<Card>(List.of(host));
                for(int i=0;i<4;i++)mine.add(LandReference.land(p,4));
                p.getZone(ZoneType.Battlefield).setCards(mine);
                var foes=foes(q,theirs);
                q.getZone(ZoneType.Battlefield).setCards(foes);
                var all=new ArrayList<Card>(foes);
                all.add(host);
                var phase=switch(window){
                    case 0,1 -> PhaseType.END_OF_TURN;
                    case 2,3,4 -> PhaseType.COMBAT_DECLARE_BLOCKERS;
                    case 8 -> PhaseType.MAIN2;
                    default -> PhaseType.MAIN1;
                };
                var active=window==1||window==2||window==3||window>6?p:q;
                game.getPhaseHandler().devModeSet(phase,active,false,7);
                if(window==2||window==3){
                    var combat=new Combat(p);
                    game.getPhaseHandler().setCombat(combat);
                    combat.addAttacker(host,q);
                    boolean blocked=window==3&&!foes.isEmpty();
                    if(blocked)combat.addBlocker(host,foes.get(0));
                    combat.setBlocked(host,blocked);
                }
                if(window==4){
                    var combat=new Combat(q);
                    game.getPhaseHandler().setCombat(combat);
                    if(!foes.isEmpty()){
                        combat.addAttacker(foes.get(0),p);
                        combat.addBlocker(foes.get(0),host);
                        combat.setBlocked(foes.get(0),true);
                    }
                }
                if(window==5)removal(q,host);
                if(window==6)burn(q,host);
                var sa=host.getSpellAbilities().stream().filter(a->a.getApi()==ApiType.FlipACoin||a.getApi()==ApiType.RollDice).findFirst().get();
                sa.setActivatingPlayer(p);
                for(int seed=0;seed<4;seed++){
                    sa.resetTargets();
                    MyRandom.setRandom(new Random(seed));
                    var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    out.printf("F %s %c %s %d %d %d %d %s%n",mode,card,theirs,window,life,seed,decision.willingToPlay()?1:0,decision.willingToPlay()?target(sa,all,q):"-");
                }
            }
            // D rows: RepeatAi.confirmAction declines Delina's optional
            // repeat.
            for(String mode:PROFILES){
                profile=mode;
                var game=game("Delina");
                var p=game.getPlayers().get(0);
                var host=script(p,"delina_wild_mage");
                p.getZone(ZoneType.Battlefield).setCards(List.of(host));
                var sa=AbilityFactory.getAbility(host.getSVar("DBLoop"),host);
                sa.setActivatingPlayer(p);
                boolean again=SpellApiToAi.Converter.get(sa).confirmAction(p,sa,null,"",null);
                out.printf("D %s %d%n",mode,again?1:0);
            }
            // B rows: BidLifeAi. Stack 0 is empty in our main phase, 1 holds
            // the opponent's Removal on our creature in their main phase,
            // 2 our own Removal on their first creature (else ours).
            for(String mode:PROFILES)
            for(char card:"MIR".toCharArray())
            for(String theirs:List.of("-","2","4","24"))
            for(int stack=0;stack<3;stack++){
                if(card!='M'&&stack!=0)continue;
                profile=mode;
                var game=game("Bid");
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                var foes=foes(q,theirs);
                q.getZone(ZoneType.Battlefield).setCards(foes);
                var ours=CurveReference.card(p,1);
                ours.setSickness(false);
                p.getZone(ZoneType.Battlefield).setCards(List.of(ours));
                var all=new ArrayList<Card>(foes);
                all.add(ours);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,stack==1?q:p,false,7);
                if(stack==1)removal(q,ours);
                if(stack==2)removal(p,foes.isEmpty()?ours:foes.get(0));
                var host=script(p,card=='M'?"mages_contest":card=='I'?"illicit_auction":"pains_reward");
                p.getZone(ZoneType.Hand).setCards(List.of(host));
                var sa=host.getFirstSpellAbility();
                sa.setActivatingPlayer(p);
                for(int seed=0;seed<4;seed++){
                    sa.resetTargets();
                    MyRandom.setRandom(new Random(seed));
                    var decision=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    out.printf("B %s %c %s %d %d %d %s%n",mode,card,theirs,stack,seed,decision.willingToPlay()?1:0,decision.willingToPlay()?target(sa,all,q):"-");
                }
            }
            // C rows: confirmBidAction for bids 0 to 11 against an opposing
            // high bidder, the answer as the high bidder, the raise, and the
            // opening bid.
            for(char card:"MIR".toCharArray())
            for(int life:new int[]{5,8,12,14,16,20}){
                profile="Default";
                var game=game("Raise");
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                p.setLife(life,null);
                var host=script(p,card=='M'?"mages_contest":card=='I'?"illicit_auction":"pains_reward");
                var sa=host.getFirstSpellAbility();
                sa.setActivatingPlayer(p);
                var ai=p.getController();
                var bits=new StringBuilder();
                for(int bid=0;bid<12;bid++)bits.append(ai.confirmBidAction(sa,PlayerActionConfirmMode.BidLife,"",bid,q)?'1':'0');
                MyRandom.setRandom(new Random(0));
                out.printf("C %c %d %s %d %d %d%n",card,life,bits,ai.confirmBidAction(sa,PlayerActionConfirmMode.BidLife,"",1,p)?1:0,
                    ai.chooseNumber(sa,"",1,9),ai.announceRequirements(sa,""));
            }
            // N rows: number choices.
            for(int leak=0;leak<2;leak++)for(int lands=0;lands<5;lands++){
                profile="Default";
                var game=game("Leak");
                var p=game.getPlayers().get(0);
                var q=game.getPlayers().get(1);
                game.getPhaseHandler().devModeSet(PhaseType.UPKEEP,p,false,7);
                var glyph=synthetic(p,"Name:Glyph","ManaCost:2","Types:Enchantment","Oracle:");
                var mine=new ArrayList<Card>(List.of(glyph));
                for(int i=0;i<lands;i++)mine.add(LandReference.land(p,4));
                p.getZone(ZoneType.Battlefield).setCards(mine);
                var owner=leak==0?p:q;
                var aura=script(owner,"power_leak");
                owner.getZone(ZoneType.Battlefield).add(aura);
                aura.attachToEntity(glyph,null,true);
                var sa=AbilityFactory.getAbility(aura.getSVar("DBPay"),aura);
                sa.setActivatingPlayer(owner);
                out.printf("N L %d %d %d%n",leak,lands,p.getController().announceRequirements(sa,""));
            }
            for(int lands=0;lands<4;lands++){
                profile="Default";
                var game=game("Hellion");
                var p=game.getPlayers().get(0);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                var host=script(p,"volcano_hellion");
                var mine=new ArrayList<Card>(List.of(host));
                for(int i=0;i<lands;i++)mine.add(LandReference.land(p,4));
                p.getZone(ZoneType.Battlefield).setCards(mine);
                var sa=AbilityFactory.getAbility(host.getSVar("TrigDmg"),host);
                sa.setActivatingPlayer(p);
                out.printf("N H %d %d %d%n",lands,p.getController().announceRequirements(sa,""),p.getController().chooseNumber(sa,"",0,99));
            }
            {
                profile="Default";
                var game=game("Numbers");
                var p=game.getPlayers().get(0);
                game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                var shapeshifter=script(p,"shapeshifter");
                var sa=AbilityFactory.getAbility(shapeshifter.getSVar("ChooseNumber"),shapeshifter);
                sa.setActivatingPlayer(p);
                out.printf("N S %d%n",p.getController().chooseNumber(sa,"",0,7));
                var yusri=script(p,"yusri_fortunes_flame");
                sa=AbilityFactory.getAbility(yusri.getSVar("TrigChooseNumber"),yusri);
                sa.setActivatingPlayer(p);
                out.printf("N Y %d%n",p.getController().chooseNumber(sa,"",1,5));
                var safe=script(p,"expert_level_safe");
                sa=AbilityFactory.getAbility(safe.getSVar("ChooseNumber"),safe);
                sa.setActivatingPlayer(p);
                for(int seed=0;seed<8;seed++){
                    MyRandom.setRandom(new Random(seed));
                    out.printf("N E %d %d%n",seed,p.getController().chooseNumber(sa,"",1,3));
                }
            }
        }
    }
}
