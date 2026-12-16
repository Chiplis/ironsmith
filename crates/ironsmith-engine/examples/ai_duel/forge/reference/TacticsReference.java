// SPDX-License-Identifier: GPL-3.0-or-later
import java.util.List;

public class TacticsReference extends RoundReference {
    public static void main(String[] args)throws Exception{
        play(args,List.of(
            new String[]{"0010G340010G025004501001000","00201340500G1200521015031100"},
            new String[]{"00A0HB400103025004501001000","0010CL405003A200521B15031100"},
            new String[]{"0012AKD00103025004501001000","00B0I2405003C200521A15031100"},
            new String[]{"0010BJ300100025004501001000","0020A1405003J200521015031100"}
        ));
    }
}
