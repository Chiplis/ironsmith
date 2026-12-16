// SPDX-License-Identifier: GPL-3.0-or-later
import forge.ai.*;
import forge.card.*;
import forge.game.*;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.ability.AbilityFactory;
import forge.game.combat.Combat;
import forge.game.phase.PhaseType;
import forge.game.player.Player;
import forge.game.zone.ZoneType;
import forge.item.PaperCard;
import forge.util.*;
import java.io.PrintWriter;
import forge.game.ability.effects.RollDiceEffect.DieRollResult;
import forge.game.player.PlayerController;
import forge.game.ability.effects.FlipCoinEffect;
import java.util.*;

public class ChanceReference extends Reference {
    public static void main(String[] args)throws Exception{
        Localizer.getInstance().initialize("en-US",args[0]+"/languages/");
        Lang.createInstance("en-US");
        CardType.Constant.ENCHANTMENT_TYPES.add("Aura");
        CardType.Constant.BASIC_TYPES.add("Forest");
        AiProfileUtil.loadAllProfiles(args[0]+"/ai/");
        var empty=java.nio.file.Files.createTempDirectory("forge-empty").toFile();
        empty.deleteOnExit();
        var path=empty.getAbsolutePath();
        new forge.StaticData(new forge.CardStorageReader(path,null,false),null,path,path,path,"LATEST_ART_ALL_EDITIONS",false,true);
        try(var out=new PrintWriter(args[1])){
            var entries=List.of(registered("A"),registered("B"));
            var rules=new GameRules(GameType.Constructed);
            var game=new Game(entries,rules,new Match(rules,entries,"Rolls"));
            var p=game.getPlayers().get(0);
            var ai=p.getController();
            for(int seed=0;seed<256;seed++)for(int size=1;size<=9;size++){
                var values=new ArrayList<Integer>();
                var dice=new ArrayList<DieRollResult>();
                for(int i=1;i<=size;i++){
                    values.add(i);
                    dice.add(new DieRollResult(i,i));
                }
                MyRandom.setRandom(new Random(seed));
                var flips=new boolean[]{(seed&1)!=0,(seed&2)!=0};
                boolean win=ai.chooseFlipResult(null,p,flips,true);
                // FlipCoinEffect asks for BOTH_CHOICES with call=true even for NoCall.
                boolean heads=ai.chooseFlipResult(null,p,FlipCoinEffect.BOTH_CHOICES,true);
                var ignore=ai.chooseRollToIgnore(values);
                var swap=ai.chooseRollToSwap(dice);
                var value=ai.chooseRollSwapValue(List.of("Power","Toughness"),2,1,3);
                boolean call=ai.chooseBinary(null,"Call the coin",PlayerController.BinaryChoiceType.HeadsOrTails);
                out.printf("%d %d %d %d %d %d %d %d%n",seed,size,win?1:0,heads?1:0,
                    values.indexOf(ignore),dice.indexOf(swap),value.equals("Power")?0:1,call?1:0);
            }
        }
    }
}
