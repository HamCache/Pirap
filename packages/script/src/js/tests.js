const VERDICTS = { passed: 0, skipped: 1, failed: 2 };
const unfinished = new Map();
let tests = 0;
const failed = (at, name, error) => {
  if (isMissingBuffer(error)) native.unsupported('Buffer', stackOf(error));
  native.test(at, name, VERDICTS.failed, describe(error), stackOf(error));
};
const passed = (at, name) => native.test(at, name, VERDICTS.passed, '', '');

const makeTest = (pm) => {
  const test = (title, check) => {
    const name = text(title);
    const at = tests;
    tests += 1;
    if (!isFunction(check)) {
      passed(at, name);
      return pm;
    }
    let isOver = false;
    const finish = (error) => {
      if (isOver) return;
      isOver = true;
      unfinished.delete(at);
      if (error) failed(at, name, error);
      else passed(at, name);
    };
    unfinished.set(at, name);
    const fail = (error) => finish(error || new Error(describe(error)));
    try {
      if (check.length > 0) {
        check(finish);
      } else {
        const result = check();
        if (result instanceof Promise || isFunction(result?.then)) Promise.resolve(result).then(() => finish(), fail);
        else finish();
      }
    } catch (error) {
      fail(error);
    }
    return pm;
  };
  test.skip = (title) => {
    native.test(tests, text(title), VERDICTS.skipped, '', '');
    tests += 1;
    return pm;
  };
  test.index = () => tests;
  return test;
};
const failUnfinished = () => {
  for (const [at, name] of unfinished) {
    native.test(at, name, VERDICTS.failed, 'the script ended before the test was done', '');
  }
};
