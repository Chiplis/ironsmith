# Sound effects

Sound effects start off. On the desktop board, click the speaker between Deck and Priority stops to turn them on at 45%. Settings → Sound effects controls the same volume. Your choice is saved on this device. Mute stops current voices and discards pending renders.

Hovering over a battlefield card shows the inspection ring silently. In the hand, each newly highlighted card plays one page sound.

Expand Sound library to audition entries. The eight gesture buttons use the same renderer as play. Press one again to move to its next take. Drag previews play at a fixed speed. At the table, the pointer controls the gain, pitch and stereo pan of the swish. Search by event name, event number, bank or media ID. A bank and media ID together identify a variant. Some media IDs occur in multiple banks. Previous and Next play the selected sound when audible.

## Data and playback

The checked-in index contains no samples. Each row records the bank, media ID, linked event names or IDs, and coarse bins for duration, spectral brightness and rise time. The catalog covers 7,671 references from the analysis inventory outside the dedicated voice and music banks. 5,004 have a named event, 2,546 have numeric event links only, and 121 have no known event. The last group is preview-only. There is no runtime dependency on the inventory, a game installation, network audio or a decoder.

The worker loads the bundled 1.65 MiB sample bank once, renders stereo at 24 kHz, and keeps a 12 MiB cache. It rotates takes within each event and avoids immediate repeats. Each recipe positions a recording by its accent, then layers material sounds, procedural resonance and stereo room reflections. Longer ambient and musical events play as short one-shots. Creature and pet voices use wordless gestures. Event matching and source game layering remain approximate.

## Source recordings

The bank contains 74 source clips and eight new sustained textures processed from those clips. The source packs are Kenney's [Casino Audio](https://kenney.nl/assets/casino-audio), [RPG Audio](https://kenney.nl/assets/rpg-audio) and [Impact Sounds](https://kenney.nl/assets/impact-sounds), released under [CC0](https://creativecommons.org/publicdomain/zero/1.0/). The game ships no reference game recordings.

For the exact file names, use the Casino and RPG sound folders from the [archived Kenney audio collection](https://github.com/ismetcabbar9-oss/kenney-audio-assets/tree/b7729283e47d38f203d85560cfda5b2c1fd6fc7e) and the audio folder from the [Impact Sounds archive](https://github.com/Boyquotes/kenney-impact-sounds-for-godot/tree/999dd1684873f8b020a3aa5b26e713da21688924). Put these three folders under a common directory. From web/ui run `python3 scripts/build-foley.py /path/to/directory` with NumPy, SciPy and FFmpeg available. The checked-in bank is ready to use without rebuilding.

## Listening checks

Compare pickup and release separately from the sound of a permanent entering play. A drag should produce a swish only after meaningful motion, then stay silent at rest. Repeated taps on a pile should sound like separate contacts. Untap should have a lighter rising body. Check the combination of mana, tap and cast at normal speed.

A dragged land keeps its face from release to landing. The stack comet carries a spell to the pile, and a resolving permanent has a separate arrival on the battlefield. The audio worker prepares each sound during the flight. Playback starts about 200 ms before a spell reaches the stack or 110 ms before a permanent lands, so the main accent coincides with contact.

The eight-event measurements use the catalog's hover, deck pickup, placement whoosh, deck placement, combat tap, combat untap, first draw and table-to-stack groups. The deck placement and whoosh groups are proxies for the release and drag gestures. Timings come from isolated source clips. The comparison player uses Ironsmith sounds on both sides.

## Mana payment

Pay, Pay & hold and keyboard confirmation all dispatch `ironsmith:mana-payout` once the local payment checks pass. The audio player maps this to `mana_payout`. Its four takes use an inward rush and a low impact. The strongest part lands around 150 ms. This cue acknowledges submission, before the engine replies. Replanning and canceling do not trigger it.

A `mana_added` effect requests `mana_hit`, a short contact around 50 ms. The payment panel and source controls have separate open, close and click cues. Keep these actions separate when changing the score, even where the catalog lists several events for one media ID. The dedicated scores live in `src/lib/audio/mana-sounds.js`. Compare `mana payout` and `mana hit` in the sound library, then check the payout together with a land tap and the panel closing.

## Stack and spell sounds

The scores in `src/lib/audio/spell-sounds.js` combine paper and wood with modeled plucked strings. Casts have a low impact and a lingering resonance. Activated abilities use a shorter knock. When an activation has no named sound, the routing uses the catalog's ability-to-stack group. Cycling and planeswalker activations keep their more specific cues.

Generic triggers use `flash_effect`. The worker rotates three voicings of this single entry during play and caches each separately. The library always previews the first. The same media ID also appears under `generic_buff` and `ability_hexproof`, which have independent scores. Resolution follows the final public color of the spell. Compare the six `card region change fly` settle events to hear the individual materials.

## Routing

The UI tracks public snapshots independently of graphics quality. It consumes the same zone and effect records as animation and compares permanent members and stack occurrences. The initial frame, deck loads and puzzle setup establish a silent baseline. Up to four cues are scheduled per state update and eight voices may overlap. The local mixer never sends audio choices to peers.

- For a new event, call `playCue('event_name', 'fallback_event')` from a UI handler or add candidates to `src/lib/audio/game-sounds.js`. An exact event ID string works too. The first registered event wins.
- Use semantic events when available. Only use card-specific routing for visible identities. A card without a dedicated effect can use a matching subtype from already cached metadata, then a generic gesture.
- The index is larger than the set of automatic routes. A preview does not imply a matching live game event. Leave unidentified IDs and absent features such as pets, tutorial dialogue and pack rewards unassigned until there is an appropriate trigger.

## Verification

From web/ui, run `node --test tests/game-sounds.test.js tests/game-sounds.browser.test.mjs` and `node scripts/check-sound-library.mjs`. The first command needs the UI dependencies, browser and local WASM package. The second renders the entire index in memory and checks uniqueness, levels, stereo differences and envelope endpoints. The optional `scripts/build-sound-index.py` regenerates the index from an analysis CSV with the original column headers. Keep the row order stable because it seeds the performances.
