# Control duration and resolution checks

Wave 11d Old Man of the Sea (46621) lost control after the victim changed
type. The ruling treats a noncreature as power zero. In continuous.rs,
ObjectPowerAtMostObject zips two optional calculated powers and returns
false when either value is absent. Check how noncreature power is
represented in this duration. The fixture first grants shroud while
retaining the creature type, then changes the type separately.

Reptilian Recruiter (53246) took control after the target was raised to
power seven and the player had no other Lizard. The initial power was one.
The compiled condition uses PowerOf tagged targeted_0. Check whether the
saved target snapshot replaces a current-power check. The negative branch
now asserts the actual power when checking control.

Old Man (46620), Rubinia (55083), Seasinger (57142) and Willow Satyr
(75367) took control after the source untapped and immediately retapped
while the ability was pending. These durations must hold continuously.
The original test constructed the stack entry after paying costs. The
revised test uses real activation and an untap effect, so that it includes
announcement history and event delivery. Recheck before classifying.

Initial results involving Merieke, Beguiler, Aminatou, Unwilling Recruit
and Akroan Conscriptor had fixture issues. They now dispatch an untap
event, keep a legal target when the source leaves, use a nonland with a
separate land control, assign X, and handle the legend choice explicitly.
