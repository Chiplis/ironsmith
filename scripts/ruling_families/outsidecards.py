"""Wishes, sideboard access and related cast instructions."""

_GROUPS = (
    ('Burning Wish', "wish", {9094, 9095, 9097}),
    ('Cunning Wish', "wish", {14583, 14584, 14586}),
    ('Death Wish', "wish", {15870, 15871, 15872, 15874}),
    ('Golden Wish', "wish", {27909, 27910, 27912}),
    ('Living Wish', "wish", {39278, 39279, 39281}),
    ('Coax from the Blind Eternities', "acquire", {12113, 12114, 12115}),
    ('Fae of Wishes // Granted', "acquire", {22406}),
    ('Glittering Wish', "acquire", {27353}),
    ('Invasion of Arcavios // Invocation of the Founders', "acquire", {33641, 33647}),
    ('Karn, the Great Creator', "acquire", {36067, 36069}),
    ('Legion Angel', "acquire", {38345, 38346}),
    ("Mastermind's Acquisition", "acquire", {41277}),
    ('North Wind Avatar', "acquire", {45789}),
    ("The Raven's Warning", "acquire", {67386, 67390}),
    ('Vivien, Arkbow Ranger', "acquire", {73438}),
    ('Extrapolate the Impossible', "many", {22209, 22210}),
    ('Research // Development', "many", {53311, 53312}),
    ('Turtles Forever', "many", {70210}),
    ('The Holodeck', "play", {67026, 67027}),
    ('Unstable Amulet', "play", {71575}),
    ('Wish', "play", {75586, 75587, 75588}),
    ('Spawnsire of Ulamog', "spawn", {61246, 61247, 61248}),
    ("Ring of Ma'rûf", "draw", {54098}),
    ('Make a Wish', "draw", {40458, 40459}),
    ('Environmental Sciences', "lesson", {21019, 21020}),
    ('Retriever Phoenix', "lesson", {53574, 53579}),
    ('Djinn of Wishes', "djinn", {17662, 17664}),
    ('Research // Development', "develop", {53309, 53310}),
    ('Culling Ritual', "ritual", {14486}),
    ('Farsight Ritual', "ritual", {22857}),
    ('Forbidden Ritual', "ritual", {24696, 24697, 24698}),
    ('Pyretic Ritual', "ritual", {50961}),
    ('Scarscale Ritual', "ritual", {56513}),
    ('Tatterkite', "ritual", {65446}),
    ('Fae of Wishes // Granted', "other", {22407}),
    ('Vivien, Arkbow Ranger', "other", {73439}),
)


def select(row, card):
    for name, group, ids in _GROUPS:
        if row["card"] == name and row["id"] in ids:
            return group
