// SPDX-License-Identifier: GPL-3.0-or-later
import java.util.ArrayList;
import java.util.List;

public class SeasonReference extends RoundReference {
    static List<String> creature(char key){
        int cost=key=='M'?1:"NT".indexOf(key)>=0?3:2;
        int power="MNOP".indexOf(key)>=0?1:2;
        var lines=new ArrayList<>(List.of("Name:Threat"+key,"ManaCost:"+cost,"Types:Creature",
            "PT:"+power+"/"+power,"Oracle:Probe."));
        switch(key){
            case 'M'->lines.add("A:AB$ Mana | Cost$ T | Produced$ G | SpellDescription$ Add {G}.");
            case 'N'->lines.add("A:AB$ DealDamage | Cost$ T | NumDmg$ 1 | ValidTgts$ Creature,Player | SpellDescription$ One damage.");
            case 'Q'->lines.add("K:Flash");
            case 'R'->lines.add("K:Lifelink");
            case 'S'->lines.add("A:AB$ Tap | Cost$ T | ValidTgts$ Creature | SpellDescription$ Tap a creature.");
            case 'O','P','T'->{
                lines.add("T:Mode$ ChangesZone | Origin$ Any | Destination$ Battlefield | ValidCard$ Card.Self | Execute$ Enter | TriggerDescription$ Enter.");
                lines.add("SVar:Enter:DB$ "+switch(key){
                    case 'O'->"Draw | Defined$ You | NumCards$ 1";
                    case 'P'->"GainLife | Defined$ You | LifeAmount$ 3";
                    default->"DealDamage | NumDmg$ 2 | ValidTgts$ Opponent";
                });
            }
            default->throw new AssertionError(key);
        }
        return lines;
    }

    public static void main(String[] args)throws Exception{
        play(args,List.of(
            new String[]{"00M034500102025004501001000","0020134050041200521015031100"},
            new String[]{"0001N2400103025004501001000","0010C24050031200521015031100"},
            new String[]{"00O0P3400103025004501001000","0020T14050031200521015031100"},
            new String[]{"00Q0R3400103025004501001000","0020S14050031200521015031100"}
        ),true);
    }
}
