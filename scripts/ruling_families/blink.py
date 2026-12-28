"""Exile/return scenarios. Resolve named programs where the fixture fits."""

# These abilities all allow an ordinary artifact creature as their target.
_UNTIL = {
    "Aang's Iceberg", "All-Fates Stalker", "Angel of Sanctions", "Banisher Priest",
    "Banishing Light", "Bishop of Binding", "Borrowed Time", "Bronzebeak Foragers",
    "Cast Out", "Celebrate the Mountain-king", "Circle of Confinement", "Citizen's Arrest",
    "Conclave Tribunal", "Deputy of Detention", "Driftgloom Coyote", "Dusk Rose Reliquary",
    "Fairgrounds Warden", "Gelatinous Cube", "Glass Casket", "Grasp of Fate",
    "Henchbots", "Hieromancer's Cage", "Hostage Taker", "Isolation Zone",
    "Ixalan's Binding", "Journey to Oblivion", "Leyline Binding", "Liminal Hold",
    "Malfunctioning Holodeck", "Mardu Siegebreaker", "Phantom Steed", "Portable Hole",
    "Prayer of Binding", "Prison Realm", "Seal Away", "Seal from Existence", "Seam Rip",
    "Silkwrap", "Stasis Snare", "Static Net", "Static Prison", "Stormplain Detainment",
    "Suspension Field", "Thopter Arrest", "Touch the Spirit Realm", "Trapped in the Screen",
    "Werefox Bodyguard", "White Auracite",
}
_INSTANT = {
    "Blur", "Cloudshift", "Daydream", "Ephemerate", "Essence Flux", "Flicker of Fate",
    "Justiciar's Portal", "Momentary Blink", "Personify", "Siren's Ruse",
    "Slip On the Ring", "Splash Portal",
}
_DELAY = {"Eerie Interlude", "Teferi's Time Twist", "Turn to Mist"}
_ACTIVATED = {"Distinguished Conjurer", "Emiel the Blessed", "Lilysplash Mentor"}
_TRIGGERED = {"Restoration Angel", "Wispweaver Angel", "Displacer Kitten", "Conjurer's Closet",
              "Teleportation Circle", "Thassa, Deep-Dwelling"}
_DELAYED_ETB = {"Glimmerpoint Stag", "Flickerwisp", "Oath of Teferi", "Skyskipper Duo",
                "Ennis, Debate Moderator", "Sentinel of the Pearl Trident"}


def select(row, card):
    text = row["comment"].replace("’", "'").lower()
    name = row["card"]
    if text.startswith(("if a token is exiled", "if a creature token is exiled")) and "cease" in text and "return" in text:
        case = "token"
    elif ("auras attached to the exiled" in text or "auras attached to an exiled" in text) and "equipment" in text and "counters" in text:
        case = "reset"
    elif text.startswith(("the exiled card returns to the battlefield immediately after",
                          "the exiled cards return to the battlefield immediately after",
                          "if it's still in exile, the exiled card returns to the battlefield immediately after")):
        case = "release"
    else:
        return None
    if name in _UNTIL:
        return "until:" + case
    if name in {"Aligned Hedron Network", "Consulate Crackdown", "Pinnacle Starcage", "Temporary Lockdown"}:
        return "mass:" + case
    if name in {"Fiend Hunter", "Oblivion Ring"}:
        return "linked:" + case
    if name in _INSTANT:
        return "spell:" + case
    if name in _DELAY:
        return "spell_end:" + case
    if name in _ACTIVATED:
        return "activated:" + case
    if name in _TRIGGERED:
        return "triggered:" + case
    if name in _DELAYED_ETB:
        return "triggered_end:" + case
    # For other exact generic reminders test only the common zone change.
    # The source's specific permission, targets, costs and timing are untested.
    if text in (
        "if a token is exiled this way, it will cease to exist and won't return to the battlefield.",
        "if a token is exiled, it ceases to exist. it won't be returned to the battlefield.",
        "if a creature token is exiled, it ceases to exist. it won't be returned to the battlefield.",
    ) or (case == "reset" and text.startswith(("auras attached to the exiled", "once the exiled"))
          and text.endswith(("will cease to exist.", "that was exiled.", "that it was."))):
        return "shared:cloudshift:" + case
    return None
