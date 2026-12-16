// SPDX-License-Identifier: GPL-3.0-or-later

public class ExtendedReference extends SpellReference {
    public static void main(String[] args) throws Exception {
        actions=new String[]{
            "Amass | Type$ Orc | Num$ 2",
            "BecomeMonarch",
            "Blight | Defined$ You | Num$ 1",
            "Cloak | Amount$ 1 | Defined$ TopOfLibrary | DefinedPlayer$ You",
            "Connive | ValidTgts$ Creature.YouCtrl",
            "DayTime | Value$ Night",
            "Discover | Num$ 3",
            "DrainMana | ValidTgts$ Player",
            "EndTurn",
            "Endure | ValidTgts$ Creature.YouCtrl | Num$ 2",
            "Explore | ValidTgts$ Creature.YouCtrl",
            "Investigate | Num$ 1",
            "Learn",
            "Manifest | Amount$ 1",
            "ManifestDread",
            "Protection | Gains$ Red | ValidTgts$ Creature",
            "ProtectionAll | Gains$ Red | ValidCards$ Creature.YouCtrl",
            "RevealHand | ValidTgts$ Player",
            "Shuffle | ValidTgts$ Player",
            "SkipTurn | NumTurns$ 1 | ValidTgts$ Player",
            "TakeInitiative",
            "TapOrUntap | ValidTgts$ Creature",
            "TimeTravel",
            "Venture | Defined$ You",
            "FlipACoin",
            "RollDice | Sides$ 6 | Amount$ 1",
            "Draw | NumCards$ 1 | Defined$ Opponent",
            "Discard | Mode$ NotRemembered | NumCards$ 1 | Defined$ Opponent",
            "GainLife | LifeAmount$ 4 | Defined$ You",
            "Phases | ValidTgts$ Permanent",
            "Mill | NumCards$ 3 | Defined$ Opponent",
            "Draw | NumCards$ 1 | Defined$ Player",
            "RevealHand | ValidTgts$ Opponent",
            "Pump | NumAtt$ +2 | NumDef$ +0 | ValidTgts$ Creature",
            "Pump | NumAtt$ +0 | NumDef$ +3 | ValidTgts$ Creature",
            "PutCounter | CounterType$ P1P1 | CounterNum$ 2 | ValidTgts$ Creature.YouCtrl",
            "DelayedTrigger | Mode$ Phase | Phase$ End of Turn | Execute$ DelayedDraw",
            "AddPhase | Phase$ Combat_Begin | ExtraPhase$ Main2"
        };
        completeCards = true;
        SpellReference.main(args);
    }
}
