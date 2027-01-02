const runBench = async (scene) => {
  const ELEMENT_WAIT = 15_000;
  const SETTLE = 1_000;
  const REST = 2_000;
  const DRIVE = 20_000;
  const LIST_TURN = 4_000;
  const SWIPE = 600;
  const STROKE = 500;
  const STROKES_PER_KIND = 4;
  const LONGEST_STEP = 50;

  const wait = (length) => new Promise((resolve) => setTimeout(resolve, length));

  const waitFor = async (selector) => {
    const deadline = performance.now() + ELEMENT_WAIT;
    while (performance.now() < deadline) {
      const element = document.querySelector(selector);
      if (element) return element;
      await wait(50);
    }
    throw new Error(`no element matches ${selector} after ${ELEMENT_WAIT / 1000} s`);
  };

  const record = (length, onFrame) =>
    new Promise((resolve, reject) => {
      const gaps = [];
      const started = performance.now();
      let previous = started;
      let frame = requestAnimationFrame(function step(now) {
        frame = requestAnimationFrame(step);
        const gap = Math.max(0, now - previous);
        gaps.push(gap);
        previous = now;
        try {
          onFrame(now - started, Math.min(gap, LONGEST_STEP));
        } catch (error) {
          cancelAnimationFrame(frame);
          reject(error);
        }
      });
      setTimeout(() => {
        cancelAnimationFrame(frame);
        gaps.push(performance.now() - previous);
        resolve({ gaps, elapsed: performance.now() - started });
      }, length);
    });

  const centerOf = (element) => {
    const { left, top, width, height } = element.getBoundingClientRect();
    return { x: left + width / 2, y: top + height / 2 };
  };

  const wheel = (target, deltaY, ctrlKey) => {
    const { x, y } = centerOf(target);
    return target.dispatchEvent(
      new WheelEvent("wheel", { deltaY, ctrlKey, clientX: x, clientY: y, bubbles: true, cancelable: true, view: window }),
    );
  };

  const countRows = async (list) => {
    list.scrollTo({ top: list.scrollHeight, behavior: "instant" });
    await wait(SETTLE);
    const places = [...list.querySelectorAll("[aria-posinset]")].map((row) => Number(row.getAttribute("aria-posinset")));
    list.scrollTo({ top: 0, behavior: "instant" });
    await wait(SETTLE);
    return Math.max(...places);
  };

  const driveList = async () => {
    const list = await waitFor('[data-bench="list"]');
    await waitFor("[aria-posinset]");
    const items = await countRows(list);
    let scrolled = 0;
    let asked = 0;
    let top = list.scrollTop;
    let direction = 1;
    let turnedAt = 0;

    const onFrame = (time, step) => {
      scrolled += Math.abs(list.scrollTop - top);
      top = list.scrollTop;
      const atEnd = direction > 0 ? top + list.clientHeight >= list.scrollHeight - 1 : top <= 0;
      if (atEnd || time - turnedAt > LIST_TURN) {
        direction = -direction;
        turnedAt = time;
      }
      const speed = 1 + 6 * Math.exp(-(time % SWIPE) / 200);
      const deltaY = direction * speed * step;
      asked += Math.abs(deltaY);
      if (wheel(list, deltaY, false)) list.scrollBy({ top: deltaY, behavior: "instant" });
    };

    return { onFrame, items, finish: () => [{ name: "list scroll", distance: scrolled, asked }] };
  };

  const driveCanvas = async () => {
    const pane = await waitFor(".react-flow__pane");
    await waitFor("[data-node-id]");
    const viewport = await waitFor(".react-flow__viewport");
    const items = document.querySelectorAll("[data-node-id]").length;
    const moved = { "pan by drag": 0, "pan by wheel": 0, zoom: 0, box: 0 };
    const asked = { "pan by drag": 0, "pan by wheel": 0, zoom: 0, box: 0 };

    const readViewport = () => new DOMMatrixReadOnly(getComputedStyle(viewport).transform);

    const send = (target, kind, { x, y }) => {
      const pressed = kind === "up" ? 0 : 1;
      const init = { clientX: x, clientY: y, button: 0, buttons: pressed, bubbles: true, cancelable: true, composed: true, view: window };
      target.dispatchEvent(new PointerEvent(`pointer${kind}`, { ...init, pointerId: 1, pointerType: "mouse", isPrimary: true }));
      target.dispatchEvent(new MouseEvent(`mouse${kind}`, init));
    };

    const pull = (name, target, reach, readDistance) => {
      const start = centerOf(target);
      asked[name] += Math.hypot(reach.x, reach.y);
      const at = (progress) => ({ x: start.x + reach.x * progress, y: start.y + reach.y * progress });
      send(target, "down", start);
      return {
        move: (progress) => send(target, "move", at(progress)),
        end: () => {
          send(target, "move", at(1));
          send(target, "up", at(1));
          return readDistance();
        },
      };
    };

    const measurePan = () => {
      const before = readViewport();
      return () => {
        const after = readViewport();
        return Math.hypot(after.e - before.e, after.f - before.f);
      };
    };

    const panByDrag = (sign) => pull("pan by drag", pane, { x: sign * 300, y: sign * 120 }, measurePan());

    const panByWheel = (sign) => ({
      move: (_, step) => {
        asked["pan by wheel"] += step / 2;
        wheel(pane, sign * step, false);
      },
      end: measurePan(),
    });

    const zoom = (sign) => {
      const before = readViewport().a;
      return {
        move: (_, step) => wheel(pane, -sign * 0.1 * step, true),
        end: () => Math.abs(readViewport().a - before) * pane.clientWidth,
      };
    };

    const findBox = (turn) => {
      const frame = pane.getBoundingClientRect();
      const boxes = [...document.querySelectorAll("[data-node-id]")].filter((box) => {
        const { x, y } = centerOf(box);
        return Math.abs(x - frame.left - frame.width / 2) < frame.width * 0.3 && Math.abs(y - frame.top - frame.height / 2) < frame.height * 0.3;
      });
      if (boxes.length === 0) throw new Error("no [data-node-id] box is near the middle of the canvas");
      return boxes[turn % boxes.length];
    };

    let heldBox;
    const box = (sign, index) => {
      if (sign > 0) heldBox = findBox(index >> 1);
      const onCanvas = () => {
        const center = centerOf(heldBox);
        const { e, f } = readViewport();
        return { x: center.x - e, y: center.y - f };
      };
      const before = onCanvas();
      return pull("box", heldBox, { x: sign * 120, y: sign * 60 }, () => {
        const after = onCanvas();
        return Math.hypot(after.x - before.x, after.y - before.y);
      });
    };

    const kinds = [
      ["pan by drag", panByDrag],
      ["pan by wheel", panByWheel],
      ["zoom", zoom],
      ["box", box],
    ];
    let stroke;
    const endStroke = () => {
      if (stroke) moved[stroke.name] += stroke.end();
      stroke = undefined;
    };

    const onFrame = (time, step) => {
      const index = Math.floor(time / STROKE);
      if (stroke?.index !== index) {
        endStroke();
        const [name, start] = kinds[Math.floor(index / STROKES_PER_KIND) % kinds.length];
        stroke = { name, index, ...start(index % 2 === 0 ? 1 : -1, index) };
      }
      stroke.move((time % STROKE) / STROKE, step);
    };

    return {
      onFrame,
      items,
      finish: () => {
        endStroke();
        return Object.entries(moved).map(([name, distance]) => ({ name: `canvas ${name}`, distance, asked: asked[name] }));
      },
    };
  };

  const post = (report) => {
    const host = window.chrome?.webview ?? window.webkit.messageHandlers.external;
    host.postMessage(JSON.stringify(report));
  };

  try {
    const { onFrame, items, finish } = await { list: driveList, canvas: driveCanvas }[scene]();
    await wait(SETTLE);
    const rest = await record(REST, () => {});
    const drive = await record(DRIVE, onFrame);
    post({ rest: rest.gaps, gaps: drive.gaps, elapsed: drive.elapsed, items, motions: finish() });
  } catch (error) {
    post({ error: String(error) });
  }
};
