# Independent review of wave 26e

- 33996 and 33997 exercise the same updated Teferi Akosa −3. The activation has no targets and choosing zero taps leaves the creature untapped. No reflexive trigger is then queued despite an opposing Ornithopter being eligible at X = 0. The one-tap branch is after this failure.
- 34002 Delver lacked trample before transformation and gained it as Insectile Aberration. Bala Ged Sanctuary also received trample from Gargantuan Slabhorn. Check transformed filtering against the modal double-faced layout. An added assertion now checks the layout predicate separately.
- 34262 Invent can return either one of Shock and Divination, but when both are requested only one reaches hand. Inspect the search count or how the two type restrictions are combined.
- 34523–34525 Island Sanctuary let the normal draw increase hand size from one to two despite the request to skip it. With an extra draw, the request list was not exhausted. Inspect whether both draw paths offer the same optional replacement. These failures precede the later attack restrictions and do not establish a combat defect.

Retest 34305 after explicitly requesting Commit in hand instead of relying on default optional selection. 34310 now accepts targets presented in separate prompts while still requiring both on the stack. 34323 now executes an actual untap effect instead of the low-level tapped-flag mutator.
