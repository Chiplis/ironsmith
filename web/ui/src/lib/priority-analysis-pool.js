import { localReplayTransfer } from './local-analysis-replay.js';

// Each member is a complete engine replica, and a seed moves into exactly one
// of them: the others get their own copy of its memory.
const copyReplay = replay => replay?.seed
  ? { ...replay, seed: { ...replay.seed, image: { ...replay.seed.image, memory: replay.seed.image.memory.slice() } } }
  : replay;

/**
 * Several priority-analysis workers behind the interface of one.
 *
 * A menu's candidate sources are independent searches over the same snapshot,
 * so `analyze` hands each engaged member one shard of them. Member 0 leads:
 * it analyses its own shard, merges the reports the pool relays from the
 * others, and is the only member whose menus and inspector answers leave the
 * pool. The scheduler above sees one worker that happens to finish sooner.
 *
 * Members start on demand. `analyze.shards` says how many this menu is worth
 * waking, so a small board costs one replica its replay and the rest nothing.
 */
export function createPriorityAnalysisPool({ size, createMember, copy = copyReplay }) {
  const members = [];
  let token = null, engaged = 1, terminated = false;
  // The cancel every member alive at the time still has to acknowledge.
  let cancelSerial = null, unacknowledged = new Set();
  const emit = data => { if (!terminated) pool.onmessage?.({ data }); };
  const reportPhase = () => emit({ type: 'phase', token,
    phase: members.slice(0, engaged).every(member => member.phase === 'search') ? 'search' : 'initializing' });
  const receive = (member, data) => {
    switch (data.type) {
      // Replay progress is per member; `markFor` answers for those a menu needs.
      case 'replica': member.mark = data.mark; return;
      case 'available':
        if (cancelSerial == null || data.cancelSerial < cancelSerial) return;
        unacknowledged.delete(member);
        // One member stuck in synchronous WASM leaves the cancel unanswered,
        // and the scheduler's recovery then replaces the whole pool.
        if (!unacknowledged.size) emit({ type: 'available', token: data.token, cancelSerial });
        return;
      case 'phase':
        if (data.token !== token) return;
        member.phase = data.phase;
        reportPhase();
        return;
      case 'shard':
        if (data.token === token) members[0].postMessage({ type: 'absorb', token, report: data.report });
        return;
      case 'error': emit(data); return;
      default: if (member === members[0]) emit(data);
    }
  };
  const member = index => {
    while (members.length <= index) {
      const created = createMember();
      Object.assign(created, { mark: null, phase: 'initializing' });
      created.onmessage = ({ data }) => { if (!terminated) receive(created, data); };
      created.onerror = event => { if (!terminated) pool.onerror?.(event); };
      members.push(created);
    }
    return members[index];
  };
  const pool = {
    onmessage: null, onerror: null,
    // The scheduler's single-worker bookkeeping; this pool tracks its own.
    replicaMark: null,
    /** The least caught-up replica among the first `shards` members, or null if one has none. */
    markFor(shards) {
      if (terminated) return null;
      let lowest = null;
      for (let index = 0; index < Math.min(Math.max(1, shards), size); index++) {
        const mark = members[index]?.mark;
        if (!mark || (lowest && mark.epoch !== lowest.epoch)) return null;
        if (!lowest || mark.position < lowest.position) lowest = mark;
      }
      return lowest;
    },
    postMessage(data) {
      if (terminated) return;
      if (data.type === 'inspector') { members[0]?.postMessage(data); return; }
      if (data.type === 'cancel') {
        cancelSerial = data.serial;
        unacknowledged = new Set(members);
        for (const each of members) each.postMessage(data);
        return;
      }
      if (data.type !== 'analyze') return;
      const { shards = 1, localReplay, ...request } = data;
      token = data.token;
      engaged = Math.max(1, Math.min(size, Math.floor(shards) || 1));
      // Copy for the helpers first: posting to the lead detaches the original.
      for (let index = engaged - 1; index >= 0; index--) {
        const target = member(index);
        target.phase = 'initializing';
        const replay = index ? copy(localReplay) : localReplay;
        target.postMessage({ ...request, shard: index, shards: engaged, localReplay: replay }, localReplayTransfer(replay));
      }
    },
    terminate() {
      terminated = true;
      for (const each of members) each.terminate();
      members.length = 0;
    },
  };
  return pool;
}
