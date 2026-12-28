# Wave 12d library transformation review

- 12333–12334 Collision of Realms leaves no Soul Wardens on the battlefield after shuffling two per player into otherwise empty libraries. Exactly one per player must return. Timing checks are blocked by this earlier failure.
- 17539–17540 Divergent Transformations reveals cards in target order B then A, even though A is active. B's Soul Warden sees A enter. These agree with reversed processing order rather than the required A then B.
- 64905 Synthetic Destiny returns both creatures, but one entering Soul Warden misses the other. The analogous Mass Polymorph simultaneous-entry witness passes.
- 50142 Primeval Spawn copied by an uncast Clone remains on the battlefield. Normal uncast Spawn and token copy controls are exiled. Check copy selection and re-evaluation of entry replacements.
- 52394 and 52396 Reality Scramble log three reveal events where the token/no-match or altered artifact scenarios expect two. The battlefield count passed. Inspect the extra event before treating this as a wrong transformation.

Pending fixture reruns include tracking the same card through library changes (17538, 53760, 53762), token cleanup (64900), unattached aura cleanup before priority (58530), and allowing both free spells in one selection (50147).
