// SPDX-License-Identifier: GPL-3.0-or-later
import java.util.List;

public class InteractionReference extends RoundReference {
    public static void main(String[] args)throws Exception{
        play(args,List.of(
            new String[]{"001089300104025004501001000","0020134050081200521015031100"},
            new String[]{"00A08B400103025004501001000","0010C7405003A200521B15031100"},
            new String[]{"0012ACD00103025004501001000","00B012405003C200521A15031100"},
            new String[]{"0010BE30010F025004501001000","0020A1405003F200521015031100"}
        ));
    }
}
