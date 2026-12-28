# Copying, meld and craft

- 29636 and 29639. Hall of Echoes initially copied a legendary creature with no legend violation. Adding two same-name legendary creatures during the exemption produced a violation before cleanup. The program uses a temporary `LegendRuleDoesntApply` restriction on objects controlled by the player. Check if its recipients are fixed at resolution. All later arrivals should be exempt until cleanup. The revised fixture refreshes state and explicitly chooses the legend to keep after expiry.
- 47935. Paradoxical Outcome on a two-card meld produced three cards in an initially empty hand instead of four. The two components should each produce a draw. The revised fixture verifies both component identities and library size first.
- 45798. Not Dead After All failed to attach a Wicked Role to each member of a returned meld. The revised test separates the return of both tapped cards from the count and attachment of the Roles.

## Fixture issues

34889 used a hand-built entry event that left the trigger stack empty. The replacement fixture copies The Enigma Jewel on Jade Seedstones, pays its actual craft cost, and checks four links and ten life gained on the real back face. The six Jewel failures at 66845, 66847, 66848, 66851, 66853 and 66854 relied on finding a trigger still in the queue. The priority path in `game_loop/priority_core.rs` can already have put it on the stack. The revised checks inspect the actual stack and retain the copy and resolution assertions. These initial failures do not establish engine defects.
