# First life gain in simultaneous combat damage

Wave 2 cases r4208 (Attended Healer) and r11763 (Cleric of Life's Bond)
both queued two triggers for their printed first-time ability. The test
expects one. The ordinary life-gain observer queued two, as specified in
the rulings, and the total life gained was six. One trampling lifelink
source damaging both a blocker and a player produced only one trigger.
Prior-gain controls r4206 and r11761 and single-event controls r4207 and
r11762 passed.

The [Zendikar Rising release notes](https://magic.wizards.com/en/news/feature/zendikar-rising-release-notes-2020-09-10)
describe two triggers for an unrestricted observer and separately describe
the first-time restriction. They do not explicitly count first-time
triggers for simultaneous gains. Treat this as a candidate requiring a
rules decision, not a confirmed violation of the quoted ruling. The
one-trigger expectation interprets only one of the two distinct gains
as the first.

Both compiled cards have a YouGainLife trigger with FirstTimeThisTurn.
In triggers/check.rs, first_time_this_turn_event ignores prior records in
the same simultaneous batch. In game_loop/turn_execution.rs the combat
queue groups first-time life losses but processes each lifelink event
separately. If the first-time gate should apply once per batch, preserve
both life-gain events and both unrestricted triggers.
