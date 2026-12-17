// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

public class AttachReference extends ControlReference {
    static final Map<String,List<String>> AURAS=new LinkedHashMap<>();
    static{
        AURAS.put("Control",List.of("ManaCost:2 U U","Types:Enchantment Aura","K:Enchant:Creature","SVar:AttachAILogic:GainControl",
            "S:Mode$ Continuous | Affected$ Card.EnchantedBy | GainControl$ You | Description$ You control enchanted creature."));
        AURAS.put("Confiscate",List.of("ManaCost:4 U U","Types:Enchantment Aura","K:Enchant:Permanent","SVar:AttachAILogic:GainControl",
            "S:Mode$ Continuous | Affected$ Permanent.EnchantedBy | GainControl$ You | Description$ You control enchanted permanent."));
        AURAS.put("Animate",List.of("ManaCost:1 B","Types:Enchantment Aura",
            "K:Enchant:Creature.inZoneGraveyard:creature card in a graveyard","SVar:AttachAILogic:Reanimate",
            "T:Mode$ ChangesZone | Origin$ Any | Destination$ Battlefield | ValidCard$ Card.Self | IsPresent$ Card.StrictlySelf | Execute$ TrigReanimate | TriggerDescription$ Reanimate.",
            "SVar:TrigReanimate:DB$ ChangeZone | Origin$ Graveyard | Destination$ Battlefield | Defined$ Enchanted | RememberChanged$ True | GainControl$ True | SubAbility$ DBAnimate",
            "SVar:DBAnimate:DB$ Animate | Defined$ Self | Keywords$ Enchant:Creature.IsRemembered:creature put onto the battlefield with CARDNAME | RemoveKeywords$ Enchant:Creature.inZoneGraveyard:creature card in a graveyard | Duration$ Permanent | SubAbility$ DBAttach",
            "SVar:DBAttach:DB$ Attach | Defined$ Remembered",
            "S:Mode$ Continuous | Affected$ Creature.EnchantedBy | AddPower$ -1 | Description$ Enchanted creature gets -1/-0."));
        AURAS.put("Curiosity",List.of("ManaCost:U","Types:Enchantment Aura","K:Enchant:Creature","SVar:AttachAILogic:Curiosity",
            "T:Mode$ DamageDone | ValidSource$ Card.AttachedBy | ValidTarget$ Opponent | Execute$ TrigDraw | TriggerZones$ Battlefield | OptionalDecider$ You | TriggerDescription$ Draw.",
            "SVar:TrigDraw:DB$ Draw | Defined$ You | NumCards$ 1"));
        AURAS.put("Rancor",List.of("ManaCost:G","Types:Enchantment Aura","K:Enchant:Creature","SVar:AttachAILogic:Pump",
            "S:Mode$ Continuous | Affected$ Creature.EnchantedBy | AddPower$ 2 | AddKeyword$ Trample | Description$ Enchanted creature gets +2/+0 and has trample."));
        AURAS.put("Flight",List.of("ManaCost:U","Types:Enchantment Aura","K:Enchant:Creature","SVar:AttachAILogic:Pump",
            "S:Mode$ Continuous | Affected$ Creature.EnchantedBy | AddKeyword$ Flying | Description$ Enchanted creature has flying."));
        AURAS.put("Spur",List.of("ManaCost:R","Types:Enchantment Aura","K:Enchant:Creature","SVar:AttachAILogic:Pump",
            "S:Mode$ Continuous | Affected$ Creature.EnchantedBy | AddPower$ 1 | AddToughness$ 1 | AddKeyword$ Haste | Description$ Enchanted creature gets +1/+1 and has haste."));
        AURAS.put("Claustrophobia",List.of("ManaCost:1 U U","Types:Enchantment Aura","K:Enchant:Creature","SVar:AttachAILogic:Curse",
            "T:Mode$ ChangesZone | ValidCard$ Card.Self | Origin$ Any | Destination$ Battlefield | Execute$ TrigTap | TriggerDescription$ Tap.",
            "SVar:TrigTap:DB$ Tap | Defined$ Enchanted",
            "R:Event$ Untap | ActiveZones$ Battlefield | ValidCard$ Creature.AttachedBy | ValidStepTurnToController$ You | Layer$ CantHappen | Description$ Enchanted creature doesn't untap during its controller's untap step."));
        AURAS.put("Prison",List.of("ManaCost:1 U","Types:Enchantment Aura","K:Enchant:Creature","SVar:AttachAILogic:KeepTapped",
            "R:Event$ Untap | ActiveZones$ Battlefield | ValidCard$ Creature.EnchantedBy | ValidStepTurnToController$ You | Layer$ CantHappen | Description$ Enchanted creature doesn't untap during its controller's untap step."));
    }
    // ours/theirs/our graveyard/their graveyard. A '+' prefix makes the
    // next creature summoning sick and '~' taps it.
    static final List<String> BOARDS=List.of("b/-/-/-","b/a/-/-","b/bc/-/-","+b/cf/-/-","bf/rd/b/-","+cf/vz/-/c",
        "dz/~c~v/a/bf","rv/A/-/-","a/AEL/-/-","+b+f/bWc/c/a","-/f~b/bc/-","~v+r/~vc/f/d");

    static Card unit(Player owner,char k){
        var lines=new ArrayList<>(List.of("Name:Unit"+k,"Oracle:Test."));
        switch(k){
            case 'a'->lines.addAll(List.of("ManaCost:1","Types:Creature","PT:1/1"));
            case 'b'->lines.addAll(List.of("ManaCost:2","Types:Creature","PT:2/2"));
            case 'c'->lines.addAll(List.of("ManaCost:4","Types:Creature","PT:4/4"));
            case 'f'->lines.addAll(List.of("ManaCost:3","Types:Creature","PT:2/2","K:Flying"));
            case 'r'->lines.addAll(List.of("ManaCost:3","Types:Creature","PT:3/3","K:Trample"));
            case 'd'->lines.addAll(List.of("ManaCost:2","Types:Creature","PT:0/4","K:Defender"));
            case 'v'->lines.addAll(List.of("ManaCost:3","Types:Creature","PT:3/3","K:Vigilance"));
            case 'z'->lines.addAll(List.of("ManaCost:2","Types:Creature","PT:0/3"));
            case 'A'->lines.addAll(List.of("ManaCost:3","Types:Artifact"));
            case 'E'->lines.addAll(List.of("ManaCost:5","Types:Enchantment"));
            case 'W'->lines.addAll(List.of("ManaCost:4","Types:Planeswalker","Loyalty:4"));
            case 'L'->lines.addAll(List.of("ManaCost:no cost","Types:Basic Land Forest"));
            default->throw new AssertionError(k);
        }
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    static List<Card> group(Player owner,String spec){
        var cards=new ArrayList<Card>();
        boolean sick=false,tapped=false;
        for(char k:spec.toCharArray()){
            if(k=='-')continue;
            if(k=='+'){sick=true;continue;}
            if(k=='~'){tapped=true;continue;}
            var c=unit(owner,k);
            c.setSickness(sick);
            c.setTapped(tapped);
            sick=false;
            tapped=false;
            cards.add(c);
        }
        return cards;
    }

    static Card card(Player owner,String name,List<String> body){
        var lines=new ArrayList<>(List.of("Name:"+name,"Oracle:Test."));
        lines.addAll(body);
        return Card.fromPaperCard(new PaperCard(CardRules.fromScript(lines),"TST",CardRarity.Common),owner);
    }

    static Game game(int players){
        var entries=new ArrayList<forge.game.player.RegisteredPlayer>();
        for(int i=0;i<players;i++)entries.add(registered("P"+i));
        var rules=new GameRules(GameType.Constructed);
        var game=new Game(entries,rules,new Match(rules,entries,"Attach"));
        game.setAge(GameStage.Play);
        return game;
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.ENCHANTMENT_TYPES.add("Curse");
        CardType.Constant.ARTIFACT_TYPES.add("Equipment");
        for(String type:LandReference.names)CardType.Constant.BASIC_TYPES.add(type);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        // FModel loads the keywords that do not stack at startup.
        for(String s:FileUtil.readFile(args[0]+"/lists/NonStackingKWList.txt"))
            if(s.length()>1)forge.game.card.CardUtil.NON_STACKING_LIST.add(s);
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                // Aura spells cast in the AI's own main phases.
                for(var aura:AURAS.entrySet())for(String board:BOARDS)for(int phase=0;phase<2;phase++){
                    var game=game(2);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var parts=board.split("/");
                    var host=card(p,aura.getKey(),aura.getValue());
                    var ours=group(p,parts[0]);
                    var theirs=group(q,parts[1]);
                    var ourGrave=group(p,parts[2]);
                    var theirGrave=group(q,parts[3]);
                    var mine=new ArrayList<Card>(ours);
                    for(int i=0;i<5;i++)mine.add(LandReference.land(p,i));
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    q.getZone(ZoneType.Battlefield).setCards(theirs);
                    p.getZone(ZoneType.Graveyard).setCards(ourGrave);
                    q.getZone(ZoneType.Graveyard).setCards(theirGrave);
                    p.getZone(ZoneType.Hand).setCards(List.of(host));
                    game.getPhaseHandler().devModeSet(phase==0?PhaseType.MAIN1:PhaseType.MAIN2,p,false,7);
                    game.getAction().checkStaticAbilities();
                    var all=new ArrayList<Card>(mine);
                    all.addAll(theirs);
                    all.addAll(ourGrave);
                    all.addAll(theirGrave);
                    var sa=host.getSpellAbilities().stream().filter(x->x.getApi()==forge.game.ability.ApiType.Attach).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    for(int seed=0;seed<4;seed++){
                        sa.resetTargets();
                        MyRandom.setRandom(new Random(seed));
                        var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                        out.printf("A %s %s %s %d %d %d%n",mode,aura.getKey(),board,phase,seed,
                            result.willingToPlay()?all.indexOf(sa.getTargetCard()):-1);
                    }
                }
                // A player curse in a three-player game.
                for(int a:new int[]{20,8,3})for(int b:new int[]{20,8,3})for(int c:new int[]{20,8,3})for(int seed=0;seed<4;seed++){
                    var game=game(3);
                    var players=game.getPlayers();
                    var p=players.get(0);
                    var host=card(p,"Hold",List.of("ManaCost:3 B B","Types:Enchantment Aura Curse","K:Enchant:Player","SVar:AttachAILogic:Curse",
                        "S:Mode$ Continuous | Affected$ Creature.EnchantedPlayerCtrl | AddPower$ -1 | AddToughness$ -1 | Description$ Creatures enchanted player controls get -1/-1."));
                    p.getZone(ZoneType.Hand).setCards(List.of(host));
                    players.get(0).setLife(a,null);
                    players.get(1).setLife(b,null);
                    players.get(2).setLife(c,null);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                    var sa=host.getSpellAbilities().stream().filter(x->x.getApi()==forge.game.ability.ApiType.Attach).findFirst().orElseThrow();
                    sa.setActivatingPlayer(p);
                    sa.resetTargets();
                    MyRandom.setRandom(new Random(seed));
                    var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    var chosen=result.willingToPlay()?sa.getTargets().getFirstTargetedPlayer():null;
                    out.printf("P %s %d %d %d %d %d%n",mode,a,b,c,seed,players.indexOf(chosen));
                }
                // Cranial Plating moved between our attackers.
                var phases=List.of(PhaseType.MAIN1,PhaseType.COMBAT_DECLARE_BLOCKERS,PhaseType.MAIN2);
                for(int phase=0;phase<3;phase++)for(int blocked=0;blocked<2;blocked++)
                for(int artifacts:new int[]{0,2,4})for(int life:new int[]{2,4,6,9})for(int other:new int[]{0,1,3})for(int seed=0;seed<4;seed++){
                    var game=game(2);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    q.setLife(life,null);
                    var plating=card(p,"Plating",List.of("ManaCost:2","Types:Artifact Equipment","K:Equip:1",
                        "S:Mode$ Continuous | Affected$ Card.EquippedBy | AddPower$ X | Description$ Equipped creature gets +1/+0 for each artifact you control.",
                        "A:AB$ Attach | Cost$ B B | AILogic$ InstantReequipPowerBuff | ValidTgts$ Creature.YouCtrl | TgtPrompt$ Select target creature you control | SpellDescription$ Attach.",
                        "SVar:X:Count$Valid Artifact.YouCtrl"));
                    var carrier=unit(p,'b');
                    var mine=new ArrayList<Card>(List.of(plating,carrier));
                    Card runner=null;
                    if(other>0){
                        runner=unit(p,other==1?'a':'r');
                        mine.add(runner);
                    }
                    for(int i=0;i<artifacts;i++)mine.add(unit(p,'A'));
                    for(int i=0;i<2;i++)mine.add(LandReference.land(p,2));
                    for(var c:mine)c.setSickness(false);
                    var wall=unit(q,'d');
                    wall.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    q.getZone(ZoneType.Battlefield).setCards(List.of(wall));
                    game.getPhaseHandler().devModeSet(phases.get(phase),p,false,7);
                    var equip=plating.getSpellAbilities().stream().filter(x->x.hasParam("AILogic")).findFirst().orElseThrow();
                    equip.setActivatingPlayer(p);
                    plating.attachToEntity(carrier,equip);
                    game.getAction().checkStaticAbilities();
                    if(phase==1){
                        var combat=new Combat(p);
                        game.getPhaseHandler().setCombat(combat);
                        combat.addAttacker(carrier,q);
                        if(runner!=null)combat.addAttacker(runner,q);
                        if(blocked==1){
                            combat.addBlocker(carrier,wall);
                            combat.setBlocked(carrier,true);
                        }
                        if(runner!=null)combat.setBlocked(runner,false);
                        if(blocked==0)combat.setBlocked(carrier,false);
                    }
                    equip.resetTargets();
                    MyRandom.setRandom(new Random(seed));
                    var result=SpellApiToAi.Converter.get(equip).canPlayWithSubs(p,equip);
                    out.printf("E %s %d %d %d %d %d %d %d%n",mode,phase,blocked,artifacts,life,other,seed,
                        result.willingToPlay()?mine.indexOf(equip.getTargetCard()):-1);
                }
            }
        }
    }
}
