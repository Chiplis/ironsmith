// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.util.*;
import java.io.PrintWriter;
import java.util.*;

// The NonStackingAttachEffect hint of AttachAi: a curse Aura cast
// while an opposing creature already carries a copy, and an Equipment
// attached while one of our creatures already carries a copy.
public class NonStackingReference extends AttachReference {
    static final String HINT="SVar:NonStackingAttachEffect:True";
    static final Map<String,List<String>> CURSES=new LinkedHashMap<>();
    static final Map<String,List<String>> GEAR=new LinkedHashMap<>();
    static{
        // Gelid Shackles without its snow ability.
        CURSES.put("Shackles",List.of("ManaCost:W","Types:Enchantment Aura","K:Enchant:Creature","SVar:AttachAILogic:Curse",HINT,
            "S:Mode$ CantBlock | ValidCard$ Creature.EnchantedBy | Description$ Enchanted creature can't block.",
            "S:Mode$ CantBeActivated | ValidCard$ Creature.EnchantedBy | Secondary$ True | Description$ Its activated abilities can't be activated."));
        // Weight of Conscience without its exile ability.
        CURSES.put("Manacles",List.of("ManaCost:1 W","Types:Enchantment Aura","K:Enchant:Creature","SVar:AttachAILogic:Curse",HINT,
            "S:Mode$ CantAttack | ValidCard$ Creature.EnchantedBy | Description$ Enchanted creature can't attack."));
        // Dreadful Apathy without its exile ability.
        CURSES.put("Apathy",List.of("ManaCost:2 W","Types:Enchantment Aura","K:Enchant:Creature","SVar:AttachAILogic:Curse",HINT,
            "S:Mode$ CantAttack,CantBlock | ValidCard$ Creature.EnchantedBy | Description$ Enchanted creature can't attack or block."));
        // Pacifism carries no hint in Forge.
        CURSES.put("Pacifism",List.of("ManaCost:1 W","Types:Enchantment Aura","K:Enchant:Creature","SVar:AttachAILogic:Curse",
            "S:Mode$ CantAttack,CantBlock | ValidCard$ Creature.EnchantedBy | Description$ Enchanted creature can't attack or block."));
        // A stacking curse: the power penalty adds up.
        CURSES.put("Weaken",List.of("ManaCost:1 B","Types:Enchantment Aura","K:Enchant:Creature","SVar:AttachAILogic:Curse",
            "S:Mode$ Continuous | Affected$ Creature.EnchantedBy | AddPower$ -2 | Description$ Enchanted creature gets -2/-0.",
            "S:Mode$ CantBlock | ValidCard$ Creature.EnchantedBy | Description$ Enchanted creature can't block."));
        GEAR.put("Spurs",List.of("ManaCost:1","Types:Artifact Equipment","K:Equip:1",HINT,
            "S:Mode$ Continuous | Affected$ Creature.EquippedBy | AddKeyword$ First Strike | Description$ Equipped creature has first strike."));
        GEAR.put("Mold",List.of("ManaCost:1","Types:Artifact Equipment","K:Equip:1",HINT,
            "S:Mode$ Continuous | Affected$ Creature.EquippedBy | SetPower$ 5 | SetToughness$ 5 | Description$ Equipped creature has base power and toughness 5/5."));
        GEAR.put("Blade",List.of("ManaCost:1","Types:Artifact Equipment","K:Equip:1",
            "S:Mode$ Continuous | Affected$ Creature.EquippedBy | AddPower$ 2 | AddToughness$ 2 | Description$ Equipped creature gets +2/+2."));
    }

    static forge.game.spellability.SpellAbility attach(Card host){
        var sa=host.getSpellAbilities().stream().filter(x->x.getApi()==forge.game.ability.ApiType.Attach).findFirst().orElseThrow();
        sa.setActivatingPlayer(host.getController());
        return sa;
    }

    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.ARTIFACT_TYPES.add("Equipment");
        for(String type:LandReference.names)CardType.Constant.BASIC_TYPES.add(type);
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        for(String s:FileUtil.readFile(args[0]+"/lists/NonStackingKWList.txt"))
            if(s.length()>1)forge.game.card.CardUtil.NON_STACKING_LIST.add(s);
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            for(String mode:List.of("Default","Cautious","Reckless","Experimental")){
                profile=mode;
                // A: our curse Aura; the opposing 4/4 may already carry a copy.
                for(var curse:CURSES.entrySet())for(char other:"abrcd".toCharArray())for(int pre=0;pre<2;pre++){
                    var game=game(2);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var host=card(p,curse.getKey(),curse.getValue());
                    var x=unit(q,'c');
                    var y=unit(q,other);
                    x.setSickness(false);
                    y.setSickness(false);
                    var mine=new ArrayList<Card>();
                    for(int i=0;i<5;i++)mine.add(LandReference.land(p,i));
                    Card copy=null;
                    if(pre==1){
                        copy=card(p,curse.getKey(),curse.getValue());
                        mine.add(copy);
                    }
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    q.getZone(ZoneType.Battlefield).setCards(List.of(x,y));
                    p.getZone(ZoneType.Hand).setCards(List.of(host));
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                    if(copy!=null)copy.attachToEntity(x,attach(copy));
                    game.getAction().checkStaticAbilities();
                    var sa=attach(host);
                    sa.resetTargets();
                    MyRandom.setRandom(new Random(0));
                    var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    var target=result.willingToPlay()?sa.getTargetCard():null;
                    out.printf("A %s %s %c %d %d%n",mode,curse.getKey(),other,pre,target==x?0:target==y?1:-1);
                }
                // E: equip a second copy; X may carry the first, Y may hold the second.
                for(var gear:GEAR.entrySet())for(char big:"cb".toCharArray())for(char other:"ra".toCharArray())
                for(int pre=0;pre<2;pre++)for(int held=0;held<2;held++){
                    var game=game(2);
                    var p=game.getPlayers().get(0);
                    var q=game.getPlayers().get(1);
                    var host=card(p,gear.getKey(),gear.getValue());
                    var x=unit(p,big);
                    var y=unit(p,'b');
                    var z=unit(p,other);
                    var mine=new ArrayList<Card>(List.of(host,x,y,z));
                    Card copy=null;
                    if(pre==1){
                        copy=card(p,gear.getKey(),gear.getValue());
                        mine.add(copy);
                    }
                    for(int i=0;i<2;i++)mine.add(LandReference.land(p,2));
                    for(var c:mine)c.setSickness(false);
                    p.getZone(ZoneType.Battlefield).setCards(mine);
                    game.getPhaseHandler().devModeSet(PhaseType.MAIN1,p,false,7);
                    var sa=attach(host);
                    if(copy!=null)copy.attachToEntity(x,attach(copy));
                    if(held==1)host.attachToEntity(y,sa);
                    game.getAction().checkStaticAbilities();
                    sa.resetTargets();
                    MyRandom.setRandom(new Random(0));
                    var result=SpellApiToAi.Converter.get(sa).canPlayWithSubs(p,sa);
                    var target=result.willingToPlay()?sa.getTargetCard():null;
                    out.printf("E %s %s %c %c %d %d %d%n",mode,gear.getKey(),big,other,pre,held,
                        target==x?0:target==y?1:target==z?2:-1);
                }
            }
        }
    }
}
