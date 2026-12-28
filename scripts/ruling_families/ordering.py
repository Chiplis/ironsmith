"""Same-time trigger ordering, mandatory choices and optional resolution."""

_CASES = {
    8513: ("Bridge from Below", "death"),
    16931: ("Devout Lightcaster", "forced"),
    18863: ("Duergar Hedge-Mage", "hedge"),
    18864: ("Duergar Hedge-Mage", "hedge"),
    18866: ("Duergar Hedge-Mage", "hedge"),
    21653: ("Eureka", "entry"),
    22675: ("Family's Favor", "forced"),
    24117: ("Flameblade Angel", "forced"),
    24172: ("Flameskull", "forced"),
    24549: ("Flumph", "forced"),
    24550: ("Flumph", "forced"),
    29114: ("Gruul Ragebeast", "forced"),
    29447: ("Gwyllion Hedge-Mage", "hedge"),
    29448: ("Gwyllion Hedge-Mage", "hedge"),
    29450: ("Gwyllion Hedge-Mage", "hedge"),
    29546: ("Hag Hedge-Mage", "hedge"),
    29547: ("Hag Hedge-Mage", "hedge"),
    29549: ("Hag Hedge-Mage", "hedge"),
    29704: ("Halo Hunter", "forced"),
    31957: ("Hypergenesis", "entry"),
    32416: ("Illusory Gains", "entry"),
    36350: ("Keeper of the Accord", "dual"),
    36351: ("Keeper of the Accord", "dual"),
    38168: ("Lazav, Dimir Mastermind", "death"),
    42186: ("Mimic Vat", "death"),
    45701: ("Noggle Hedge-Mage", "hedge"),
    45702: ("Noggle Hedge-Mage", "hedge"),
    45704: ("Noggle Hedge-Mage", "hedge"),
    49720: ("Portcullis", "entry"),
    52321: ("Razing Snidd", "dual"),
    52977: ("Relentless Dead", "dual"),
    57522: ("Selkie Hedge-Mage", "hedge"),
    57523: ("Selkie Hedge-Mage", "hedge"),
    57525: ("Selkie Hedge-Mage", "hedge"),
    58424: ("Sheoldred, the Apocalypse", "dual"),
    61064: ("Soulherder", "step"),
    61201: ("Sparkcaster", "dual"),
    65369: ("Taranika, Akroan Veteran", "forced"),
    65370: ("Taranika, Akroan Veteran", "forced"),
    68284: ("Throne of the God-Pharaoh", "step"),
    71270: ("Underworld Cerberus", "death"),
}


def select(row, card):
    case = _CASES.get(row["id"])
    if case and row["card"] == case[0]:
        return case[1]
