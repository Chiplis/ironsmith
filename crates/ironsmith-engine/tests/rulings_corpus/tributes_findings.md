## Wave 17b multiplayer choices

Nine of 54 checks failed before fixture review.

- 9596 Canker Abomination prompted once for the opponent. B controlled two creatures and C one. Selecting B produced zero −1/−1 counters instead of two on the resolved permanent.
- 18822 Dubious Challenge with one available creature and a single-card choice failed during resolution because the collection complement had no selected-card tag. This happened before the opponent's choice could be verified.
- 3140 Archfiend of Depravity reported a missing iterated player. Retest via an actual end step trigger because a manually staged effect lacks trigger context.

Hold six failures out of engine counts pending rerun. Gluntch 27437–38 produced correct outcomes, but with three seats the third choice was forced. Added a fourth seat. The four pile cases selected the opponent but used object selection instead of a dedicated partition prompt. The revised fixture checks the dividing player in either prompt.
