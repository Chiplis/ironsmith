import test from 'node:test';
import assert from 'node:assert/strict';
import { isPermanentAction, isUnlockDoorAction } from '../src/lib/battlefield-actions.js';
import { interactiveRulesView, permanentActionRulesLines } from '../src/lib/inspector-ability-lines.js';

const unlock = (label, door) => ({ kind: 'special_action', object_id: 7, label,
  action_ref: { kind: 'special_action', action: { kind: 'unlock_room_door', room_id: 7, ...(door && { door }) } } });

test('unlocking a door is an action on the permanent; other special actions are not', () => {
  assert.ok(isUnlockDoorAction(unlock('{U}: Unlock Bottomless Pool')));
  assert.ok(isPermanentAction(unlock('{U}: Unlock Bottomless Pool')));
  assert.ok(isPermanentAction({ kind: 'activate_ability', object_id: 7 }));
  assert.equal(isPermanentAction({ kind: 'activate_ability' }), false);
  assert.equal(isPermanentAction({ kind: 'special_action', object_id: 7,
    action_ref: { kind: 'special_action', action: { kind: 'foretell', card_id: 7 } } }), false);
});

test('each locked door gets its own interactive rules line', () => {
  const doors = [unlock('{U}: Unlock Bottomless Pool', 'current'), unlock('{4}{U}: Unlock Locker Room')];
  const { lines, actions } = permanentActionRulesLines(doors);
  assert.deepEqual(lines, ['{U}: Unlock Bottomless Pool.', '{4}{U}: Unlock Locker Room.']);
  const view = interactiveRulesView(lines.join('\n'), lines.join('\n'), actions);
  assert.deepEqual([0, 1].map(line => view.actions.get(line).map(action => action.label)),
    doors.map(action => [action.label]));
});
