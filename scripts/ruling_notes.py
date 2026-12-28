"""Conservative classification of reviewed notes in Wizards' rulings feed.

Match the complete comment, so new text with an additional gameplay claim
stays in the review queue. Sideboard limits, fair dice, how face-down cards
are distinguished, and simultaneous secret reveals all remain testable.
"""

_QUOTES = str.maketrans("’“”", "'\"\"")
_COUNTERS = (
    "Keep track of how many {kind} counters each player has. Potential ways to track "
    "this include writing {pronoun} down on paper or using dice, but any method that "
    "is clear and mutually agreeable is fine."
)
_TOURNAMENT = (
    " (At higher levels of tournament play, dice may not be allowed for tracking "
    "counters that players have.)"
)

_NOTES = {
    "flavor or literary commentary": {
        "Jump Scare's versatility makes it an excellent example for card interactions explained in many other release notes entries. Boo!",
        'Minsc has asked us (repeatedly) to let you know that Boo is the only miniature giant space hamster in the Realms.',
        'A haiku has five syllables in the first and third lines and seven in the second line.',
    },
    "set release order": {
        'Helm of Kaldra is the third card in the Kaldra cycle. Sword of Kaldra was in the Mirrodin set. Shield of Kaldra was in the Darksteel set.',
    },
    "flavor quote": {
        'The beast at Tanagra. Kiteo, his eyes closed. Temba, his arms wide. Sokath, his eyes uncovered.',
    },
    "geology joke": {
        'Stalactites are the ones that hang from the ceilings of caves. You might be thinking of stalagmites.',
    },
    "unearth cross-reference": {
        'See also "Returning Keyword Ability: Unearth" in the General Notes section.',
    },
    "printing context": {
        'The draconic Planeswalker Nicol Bolas is not featured in the Aether Revolt set. He must be up to something nefarious elsewhere.',
    },
    "cascade cross-reference": {
        'See also "Returning Keyword Ability: Cascade" in the General Notes section.',
    },
    "artwork correction": {
        "This card's printing in Nissa's Kaladesh Planeswalker Deck has an incorrect artist credit. The correct artist is Magali Villeneuve.",
    },
    "rules document cross-reference": {
        'See also "New Keyword Ability: Ravenous" in General Notes.',
    },
    "illustrator attribution": {
        'The artist is actually Justin Hampton.',
    },
    "tournament conduct": {
        "While controlling an opponent, you can't make any choices or decisions for that player related to tournament rules. You can't make them concede or have them agree to an intentional draw.",
    },
    "play on a card name": {
        "Taking a break and looking at the horizon is said to help those suffering with motion sickness. It won't remove the enchantment, but it can't really hurt either.",
    },
    "Roman numeral joke": {
        "In most cases where the value of X isn't defined in the text of a card, its controller chooses the value of X. However, the X in King Darien's name is always 10.",
    },
    "printing history": {
        "There is no card named God-Pharaoh's Gift in this set. During the upcoming Hour of Devastation set, you may prove worthy of receiving it.",
    },
    "card reference lookup": {
        'Official card text for each card Garth One-Eye references can be found using the Gatherer card database at Gatherer.Wizards.com.',
    },
    "section heading": {
        '---------- The following rulings focus on the "protection from" keyword ----------',
        '---------- The following rulings focus on the phasing keyword ----------',
        "---------- The following rulings focus on what it means if your life total can't change ----------",
        'The following rulings focus on the "protection from everything" keyword:',
        'The following rulings focus on the phasing keyword:',
        "The following rulings focus on what it means if a player's life total can't change:",
    },
    "artist credit correction": {
        "This card's printing in Nissa's Kaladesh Planeswalker Deck has an incorrect artist credit. The correct artist is Christine Choi.",
    },
    "optional table talk": {
        "In a multiplayer game, the targeted opponent may choose what information to share with others if that player wants advice on how to split the cards, but that player doesn't have to share any information at all.",
    },
    "pregame seating agreement": {
        "In a multiplayer game, players may use any mutually agreeable method to determine seating order after they've chosen decks but before the game begins. If players can't agree, they should be seated randomly.",
        "In a multiplayer game, players may use any mutually agreeable method to determine seating order after they've chosen decks but before the game begins. If players can't agree (perhaps because Pramikon has them worried about who their nearest opponent is), players should be seated randomly.",
    },
    "printing information": {
        'There are two versions of this card, each with different art. The cards are numbered 160a/306 and 160b/306. The art has no effect on game play.',
    },
    "paper recordkeeping advice": {
        'Each game pack includes a card labeled "Experience" with the suggestion "Place your '
        'experience counters here." This card isn\'t required for play. It\'s simply a convenient '
        'spot to put your experience counters, which can be represented with dice, glass beads, '
        'or other small items.',
        _COUNTERS.format(kind="rad", pronoun="them"),
        _COUNTERS.format(kind="energy", pronoun="them"),
        _COUNTERS.format(kind="energy", pronoun="them") + _TOURNAMENT,
        _COUNTERS.format(kind="energy", pronoun="theme") + _TOURNAMENT,
        "There are several ways to secretly choose one of the creature types, "
        "including writing that type on a piece of paper that's kept with A Killer Among Us.",
        "There are several ways to secretly choose an opponent, including writing "
        "that player's name on a piece of paper that's kept with Emissary of Grudges.",
        "There are several ways to secretly choose an opponent, including writing "
        "that player's name on a piece of paper that's kept with Stalking Leonin.",
        "There are several ways to secretly choose an opponent. Perhaps the most popular "
        "way is to write the chosen player's name on a piece of paper that is kept with Guardian Archon.",
    },
    "paper play logistics": {
        "For each card with eternalize, a corresponding game play supplement token can be found "
        "in some Hour of Devastation booster packs. These supplements are not required to play "
        "with cards with eternalize; you can use the same items to represent an eternalized "
        "token as you would any other token.",
        "For each card with embalm, a corresponding game play supplement token can be found in "
        "some Amonkhet booster packs. These supplements are not required to play with cards "
        "with embalm; you can use the same items to represent an embalmed token as you would "
        "any other token.",
        "If X is a very large number, you may be required to roll more dice than you physically "
        "can in a reasonable time frame. In such cases, we encourage you to use digital resources "
        "for simulating die rolls or generating random numbers.",
        "When it comes to choice of items, use common sense. Items should be small enough to hide "
        "but large enough to count. Make it clear what kind of object you are hiding beforehand. "
        "For example, one player may choose coins and the other may choose dice. If you can't find "
        "something convenient to hide, write numbers on a piece of paper and reveal the numbers. "
        "Make sure the numbers are unambiguous (for example, underline a 6 or 9 so it can't be misread).",
    },
    "tournament administration": {
        "In tournaments, you must be able to shuffle your entire deck within a reasonable amount of time.",
        "Tournament events have more specific rules regarding dice and die-rolling. For more "
        "information, please see the most recent version of the Magic Tournament Rules at "
        "https://wpn.wizards.com/en/document/magic-gathering-tournament-rules.",
        "The controlling player also can't make any choices or decisions for the player being "
        "controlled that would be called for by the tournament rules (such as whether to take "
        "an intentional draw or whether to call a judge).",
        "You also can't make any choices or decisions for the player that would be called for by "
        "the tournament rules (such as whether to take an intentional draw or whether to call a judge).",
    },
    "printed frame description": {
        "Each double-faced card has an icon in the top-left corner of each face. For modal "
        "double-faced cards in this set, these icons are a single black triangle for the "
        "front face, and a double white triangle for the back face.",
        "One or both faces of a double-faced card may include a reminder about what's on "
        "the other face. This reminder text has no effect on gameplay.",
        "There is a single triangle icon in the top left corner of the front face. There is a "
        "double triangle icon in the top left corner of the back face.",
        "Each station card has one or more striations in its text box. Each striation is "
        "preceded by a station symbol—a circle surrounding a number and a plus sign.",
        "Cards with devoid use frames that are variations of the transparent frame traditionally "
        "used for Eldrazi. The top part of the card features some color over a background based "
        "on the texture of the hedrons that once imprisoned the Eldrazi. This coloration is intended "
        "to aid deckbuilding and game play.",
    },
    "printing trivia": {
        "Modal spells and cards with modal abilities printed prior to the Khans of Tarkir "
        "release didn't use bulleted lists for the modes; these cards have received errata "
        "in the Oracle card reference.",
        "Modal spells printed prior to the Khans of Tarkir™ release didn't use bulleted "
        "lists for the modes; these cards have received errata in the Oracle card reference.",
        'There is a typographical error in the title of the card so that the "Ae" does not appear.',
        "XLVIII is forty-eight.",
        'There are many important moments in the story, but the most crucial—called "story spotlights"—'
        "are shown on cards. These cards have the Planeswalker symbol in their text box; this symbol "
        "has no effect on gameplay. You can read more about these events in the official Magic fiction "
        "at http://www.mtgstory.com.",
    },
    "mechanics article link only": {
        "For more information on double-faced cards, see the Ixalan mechanics article "
        "(http://magic.wizards.com/en/articles/archive/feature/ixalan-mechanics).",
        "For more information on double-faced cards, see the Shadows over Innistrad mechanics article "
        "(http://magic.wizards.com/en/articles/archive/feature/shadows-over-innistrad-mechanics).",
        "For more information on meld cards, see the Eldritch Moon mechanics article "
        "(https://magic.wizards.com/en/articles/archive/feature/eldritch-moon-mechanics-2016-06-27).",
    },
    "paper safety joke": {
        "Whatever you do, don't eat the cards. (Also, don't make the pizzas pictured on the "
        "cards. You don't have the digestive system of a Ninja Turtle.)",
        "Whatever you do, don't eat the delicious cards.",
        "Whatever you do, don't eat your opponents' delicious cards.",
        "Don't play with this card near any important paperwork. We can't take responsibility for what happens.",
        "If the second ability of Revel in Riches causes you to win the game, please refrain from "
        "throwing your Treasure tokens into the air as this may distract or injure other players.",
    },
    "flavor joke": {
        "If Professor Onyx seems familiar, it's probably because you've seen this type of planeswalker before.",
        "The Loading Zone is for immediate loading and unloading only. There is no stopping in the Loading Zone. (Especially not if it was warped.)",
        "Its terrible secret is that it always forgets to call home on Mother's Day.",
        "Asmoranomardicadaistinaculdacar is pronounced just like it's spelled.",
        "Puff of smoke not included.",
        "Brushwaggs know what they did.",
        "Phelia is a good dog.",
        "We recommend keeping your Bag of Holding far, far away.",
        "Ribbit.",
    },
}

_REASONS = {text: reason for reason, texts in _NOTES.items() for text in texts}


def source_issue(row):
    """Report unusable data separately so it cannot count as covered or informational."""
    if not (row.get("comment") or "").strip():
        return "missing or whitespace-only ruling text"
    for subject, referenced in (
        ("Knight Rampager", "Let the Galaxy Burn"),
        ("Mount Doom", "Moria Marauder"),
        ("Mystic Redaction", "Necrogoyf"),
        ("Siege of Towers", "Shattering Spree"),
    ):
        if row.get("card") == subject and referenced in row["comment"]:
            return f"Ruling assigned to {subject} describes {referenced}."
    for check in row.get("checks", ()):
        if check["scenario"].startswith("shared:awakening:"):
            return "These instructions describe Abuelo's Awakening but are filed under Abuelo, Ancestral Echo."
        if check["scenario"].startswith(("unsupported:subject-mismatch", "unsupported:Astarion has no power-based X")):
            return "The named subject lacks the ability described in this ruling."
    return None


def non_gameplay(row):
    text = (row.get("comment") or "").translate(_QUOTES).strip()
    return _REASONS.get(text)
