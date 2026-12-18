// A stack arrival is pending from the moment its entry mounts until its card
// frame first shows (the comet lands). Priority countdowns wait for it.
const pending = new Set();
const listeners = new Set();
const publish = () => listeners.forEach(listener => listener());
export const stackArrivalActivity = {
  subscribe(listener) {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
  getSnapshot: () => pending.size,
};

export function beginStackArrival() {
  const token = {};
  pending.add(token);
  publish();
  return () => {
    if (pending.delete(token)) publish();
  };
}
