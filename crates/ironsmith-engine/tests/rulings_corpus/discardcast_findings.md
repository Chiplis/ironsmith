# Casting and exile checks

Wave 19b observations pending rerun of the added controls.

- 3914. After discard, Asmoranomardicadaistinaculdacar was offered and selected but left the one red mana unspent. Check that the cast completes and requires payment. Added a no-mana comparison and stack assertion to separate payment from incomplete casting.
- 10472. Cemetery Illuminator exiled an artifact. The artifact back face The Omenkeel was unavailable from library top with two mana. Added link and ordinary artifact controls to distinguish face permission from general library access.
- 27086. Glarb correctly denied a spell costing XUU with only 1UU available, but still denied it with 2UU when X could reach two. Added a fixed mana value four control.
- 51188. Queen Kayla bin-Kroog drew four cards but the mana value one artifact failed to enter under Rest in Peace. Replacing the discard destination with exile should still allow the discarded artifacts to enter. Compare 51187 without replacement.

67399 used a raw attachment that fell off before the intentional detach. Changed to engine attachment with a precondition check. Exclude from bug counts pending rerun.
