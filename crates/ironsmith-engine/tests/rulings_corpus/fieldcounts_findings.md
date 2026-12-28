## Wave 17b land and permanent counts

Seven of 66 checks failed before fixture review.

- 3073 Archaeomancer's Map had no trigger when B reached four lands against A's three. The equal-count negative control passed. Added explicit counts immediately before inspecting triggers.
- 11372 Chrome Replicator generated one trigger when A had only one Grizzly Bears and the Replicator itself. There was no pair of like-named nonland permanents. Inspect whether the compiled condition applies only at resolution.
- 9812 Caravan Vigil after a death and 56610 Scholar of New Horizons against two lands left zero lands in hand and zero on the battlefield when declining the battlefield option. Both libraries started with six Plains. Added a library count diagnostic to distinguish failing to search from missing the fallback move.
- 29567 Hagra Mauling was unavailable at {1}{B}{B} with B controlling Plains and Grizzly Bears and C controlling no lands. Recheck with both faces registered. The negative control with an Island for C passed.
- 12360 Colossal Clone Master had zero power instead of two. Added explicit copy acceptance, name and refresh checks to distinguish failed copying from characteristic evaluation.

Exclude 67286 pending rerun. The Necrobloom itself was counted as a Plant, yielding eight instead of seven. Count only tokens.
