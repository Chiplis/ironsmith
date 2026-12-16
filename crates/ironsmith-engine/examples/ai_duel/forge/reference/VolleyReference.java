// SPDX-License-Identifier: GPL-3.0-or-later
public class VolleyReference {
    public static void main(String[] args)throws Exception{
        SiphonReference.check(args, false, new String[]{
                "EachDamage | ValidCards$ Creature | EachToItself$ True | NumDmg$ Count$CardPower",
                "EachDamage | ValidCards$ Creature.YouCtrl | ValidTgts$ Player | NumDmg$ Count$CardPower",
                "EachDamage | ValidCards$ Creature.YouCtrl | ValidTgts$ Opponent | NumDmg$ 1",
                "EachDamage | ValidCards$ Creature.YouCtrl | ValidTgts$ Creature.YouDontCtrl | NumDmg$ Count$CardPower",
                "EachDamage | ValidCards$ Creature | Defined$ CardController | NumDmg$ 2"
            });
    }
}
