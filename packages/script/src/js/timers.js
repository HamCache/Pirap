const timers = new Map();
let lastTimer = 0;
const addTimer = (name, repeats) =>
  ({
    [name](action, delay, ...inputs) {
      if (!isFunction(action)) throw new TypeError(`${name} requires a function`);
      const every = Math.max(Number(delay) || 0, 0);
      lastTimer += 1;
      timers.set(lastTimer, { action, inputs, every, repeats, due: native.now() + every });
      return lastTimer;
    },
  })[name];
const dropTimer = (id) => {
  timers.delete(Number(id));
};
const nextTimer = () => {
  let next;
  for (const [id, timer] of timers) if (!next || timer.due < next.timer.due) next = { id, timer };
  return next;
};
const runTimer = () => {
  const next = nextTimer();
  const now = native.now();
  if (!next || next.timer.due > now) return false;
  const { id, timer } = next;
  if (timer.repeats) timer.due = now + Math.max(timer.every, 1);
  else timers.delete(id);
  try {
    timer.action(...timer.inputs);
  } catch (error) {
    report(error);
  }
  return true;
};
const untilTimer = () => {
  const next = nextTimer();
  return next ? Math.max(next.timer.due - native.now(), 0) : -1;
};
