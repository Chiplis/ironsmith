### Wave 17b independent review

- **64614 Swift Reconfiguration** turned Blade of the Oni into a noncreature Vehicle, but retained Equipment after state-based actions. The same row family passed with a plain creature and an existing Vehicle. Check subtype replacement when a type such as Artifact persists.
- **30563 Hemlock Vial** failed to grant deathtouch to the equipped creature at resolution. Bonesplitter was attached to the creature before activation. The assertion failed before the later reattachment, so the later snapshot behavior remains unknown. Check how the equipped creature and Equipment filters are combined.

The Midnight Clock setup dropped the returned counter event and the Tamiyo's Compleation setup bypassed attachment legality. Both were corrected for rerun.
