/*
 * Copyright (C) 2026  Halantar
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://gnu.org>.
 */

/*
  3D-набор Terminal: куб, цель, чат и алерт.

  Проверяем то, что легко сломать незаметно: жёсткую привязку к теме (на чужой
  теме не должно быть ни DOM, ни цикла), подписки на нужные события и то, что
  окна собираются как терминальные панели — вкладка с приглашением, ASCII-шкала
  цели и вывод команды в алерте.
*/

const EventBus = require("../overlay/event-bus");
const { EVENT_TYPES } = require("../shared/events");
const WidgetTerminalCube = require("../overlay/widgets/terminal-cube-widget");
const WidgetTerminalGoal = require("../overlay/widgets/terminal-goal-widget");
const WidgetTerminalChat = require("../overlay/widgets/terminal-chat-widget");
const WidgetTerminalHoloAlert = require("../overlay/widgets/terminal-holo-alert-widget");
const WidgetTerminalSysinfo = require("../overlay/widgets/terminal-sysinfo-widget");
const WidgetTerminalRecent = require("../overlay/widgets/terminal-recent-widget");
const WidgetTerminalTicker = require("../overlay/widgets/terminal-ticker-widget");
const WidgetManager = require("../overlay/widgets/widget-manager");

// ---- минимальные заглушки DOM и canvas ----

function makeCtx2D() {
  const gradient = { addColorStop: jest.fn() };
  const ctx = {
    createLinearGradient: jest.fn(() => gradient),
    createRadialGradient: jest.fn(() => gradient),
    fillText: jest.fn(),
    strokeText: jest.fn(),
    setLineDash: jest.fn(),
    quadraticCurveTo: jest.fn(),
    roundRect: jest.fn(),
  };
  [
    "setTransform",
    "transform",
    "clearRect",
    "save",
    "restore",
    "beginPath",
    "moveTo",
    "lineTo",
    "closePath",
    "fill",
    "fillRect",
    "strokeRect",
    "stroke",
    "clip",
    "arc",
  ].forEach((method) => (ctx[method] = jest.fn()));
  return ctx;
}

function makeEl(tag) {
  const isCanvas = tag === "canvas";
  const ctx2d = isCanvas ? makeCtx2D() : null;
  const classSet = new Set();
  const el = {
    tagName: (tag || "div").toUpperCase(),
    className: "",
    dataset: {},
    style: {
      setProperty(key, value) {
        this[key] = value;
      },
    },
    classList: {
      add: (...classes) => classes.forEach((name) => classSet.add(name)),
      remove: (...classes) => classes.forEach((name) => classSet.delete(name)),
      toggle: (name, force) => {
        const on = force === undefined ? !classSet.has(name) : force;
        if (on) classSet.add(name);
        else classSet.delete(name);
        return on;
      },
      contains: (name) => classSet.has(name),
    },
    innerHTML: "",
    textContent: "",
    width: 0,
    height: 0,
    clientWidth: 320,
    clientHeight: 80,
    offsetHeight: 0,
    offsetWidth: 0,
    scrollTop: 0,
    scrollHeight: 0,
    parentNode: null,
    children: [],
    isConnected: true,
    animate: jest.fn(),
    appendChild(child) {
      child.parentNode = this;
      this.children.push(child);
      return child;
    },
    removeChild(child) {
      const index = this.children.indexOf(child);
      if (index >= 0) this.children.splice(index, 1);
      child.parentNode = null;
      return child;
    },
    remove() {
      if (this.parentNode) this.parentNode.removeChild(this);
    },
    querySelector() {
      return null;
    },
    getContext(type) {
      return isCanvas && type === "2d" ? ctx2d : null;
    },
    addEventListener() {},
    removeEventListener() {},
    _ctx: ctx2d,
  };
  Object.defineProperty(el, "firstChild", {
    get() {
      return this.children[0] || null;
    },
    configurable: true,
  });
  return el;
}

function createRaf() {
  let id = 0;
  const queue = [];
  return {
    request: (fn) => {
      const handle = ++id;
      queue.push({ handle, fn });
      return handle;
    },
    cancel: (handle) => {
      for (let i = queue.length - 1; i >= 0; i--) {
        if (queue[i].handle === handle) queue.splice(i, 1);
      }
    },
    pending: () => queue.length,
    flush: (now) => queue.splice(0).forEach((entry) => entry.fn(now)),
  };
}

function makeContext(theme) {
  return {
    bus: new EventBus(),
    EVENT_TYPES,
    theme,
    state: { goal: { title: "Цель", current: 50, target: 100, currency: "RUB" } },
    escapeHtml: (value) => String(value),
    escapeAttr: (value) => String(value),
    formatMoney: (value) => String(value),
    currencySymbol: (value) => String(value),
    renderEmotes: (message) => message,
    t: (key) => key,
    readCssVar: () => "",
    ICONS: { follow: "<svg></svg>", donation: "<svg></svg>" },
  };
}

function item(type, overrides = {}) {
  return { id: type, type, x: 0, y: 0, w: 24, h: 12, z: 0, visible: true, config: {}, renderType: "2d", ...overrides };
}

let raf;
let clock;
let originalGlobals;

beforeEach(() => {
  raf = createRaf();
  clock = 0;
  originalGlobals = {
    document: global.document,
    window: global.window,
    requestAnimationFrame: global.requestAnimationFrame,
    cancelAnimationFrame: global.cancelAnimationFrame,
    performance: global.performance,
  };
  global.document = { createElement: (tag) => makeEl(tag) };
  global.window = { devicePixelRatio: 1, addEventListener() {}, removeEventListener() {} };
  global.requestAnimationFrame = raf.request;
  global.cancelAnimationFrame = raf.cancel;
  global.performance = { now: () => clock };
});

afterEach(() => {
  global.document = originalGlobals.document;
  global.window = originalGlobals.window;
  global.requestAnimationFrame = originalGlobals.requestAnimationFrame;
  global.cancelAnimationFrame = originalGlobals.cancelAnimationFrame;
  global.performance = originalGlobals.performance;
});

describe("WidgetTerminalCube", () => {
  const cubeItem = () => item("terminal-cube", { renderType: "canvas", w: 22, h: 18 });

  test("скрыт до алерта, затем показывает куб и запускает цикл", () => {
    const context = makeContext("terminal");
    const widget = new WidgetTerminalCube(cubeItem(), context);
    widget.mount(makeEl("div"));

    expect(widget.element.tagName).toBe("CANVAS");
    expect(widget.element.style.opacity).toBe("0");
    expect(raf.pending()).toBe(0);

    context.bus.emit(EVENT_TYPES.ALERT, { kind: "follow", durationMs: 5000 });
    expect(widget.element.style.opacity).toBe("1");
    expect(raf.pending()).toBe(1);

    raf.flush(1000);
    expect(widget.ctx.clearRect).toHaveBeenCalled();
    expect(widget.ctx.fill).toHaveBeenCalled();
    expect(widget.ctx.stroke).toHaveBeenCalled();

    widget.unmount();
    expect(raf.pending()).toBe(0);
  });

  test("не запускает цикл на чужой теме", () => {
    const widget = new WidgetTerminalCube(cubeItem(), makeContext("sf"));
    widget.mount(makeEl("div"));
    expect(raf.pending()).toBe(0);
    widget.unmount();
  });
});

describe("WidgetTerminalGoal", () => {
  test("монтируется в терминальной панели и рисует ASCII-шкалу", () => {
    const context = makeContext("terminal");
    const widget = new WidgetTerminalGoal(item("terminal-goal"), context);
    widget.mount(makeEl("div"));

    expect(widget.windowEl).toBeTruthy();
    expect(widget.element.classList.contains("terminal-surface")).toBe(true);
    expect(widget.titleEl.textContent).toBe("Цель");
    expect(widget.barEl.innerHTML).toContain("50%");
    expect(widget.barEl.innerHTML).toContain("█");
    expect(widget.amountEl.innerHTML).toContain("50");

    context.state.goal = { title: "Новая", current: 75, target: 100, currency: "USD" };
    context.bus.emit(EVENT_TYPES.GOAL_UPDATE, context.state.goal);
    expect(widget.titleEl.textContent).toBe("Новая");
    expect(widget.barEl.innerHTML).toContain("75%");

    widget.unmount();
  });

  test("без фона снимает корпус панели, но оставляет шкалу", () => {
    const widget = new WidgetTerminalGoal(
      item("terminal-goal", { config: { showBackground: false } }),
      makeContext("terminal"),
    );
    widget.mount(makeEl("div"));
    expect(widget.element.classList.contains("terminal-surface")).toBe(false);
    expect(widget.barEl).toBeTruthy();

    widget.update({ config: { showBackground: true } });
    expect(widget.element.classList.contains("terminal-surface")).toBe(true);
    widget.unmount();
  });

  test("CRT-шрифт пересчитывает шкалу", () => {
    const widget = new WidgetTerminalGoal(item("terminal-goal"), makeContext("terminal"));
    widget.mount(makeEl("div"));
    widget._cellWidth = 7;
    widget._signWidth = 7;

    widget.update({ config: { crtFont: true } });
    expect(widget.element.classList.contains("is-crt-font")).toBe(true);
    // Ширина знакоместа у VT323 другая — замер сбрасывается.
    expect(widget._cellWidth).toBe(0);
    widget.unmount();
  });

  test("нижней строки состояния нет, CRT-тумблер работает", () => {
    const widget = new WidgetTerminalGoal(item("terminal-goal"), makeContext("terminal"));
    widget.mount(makeEl("div"));

    // Нижняя полоска со статусом у цели убрана: окно не выше остальных.
    expect(widget.windowEl.children.some((child) => child.className === "terminal-status")).toBe(
      false,
    );
    expect(widget.element.dataset.crt).toBe("on");

    widget.update({ config: { crt: false } });
    expect(widget.element.dataset.crt).toBe("off");
    widget.unmount();
  });

  test("не инициализируется на чужой теме", () => {
    const widget = new WidgetTerminalGoal(item("terminal-goal"), makeContext("sf"));
    widget.mount(makeEl("div"));
    expect(widget.windowEl).toBeNull();
    widget.unmount();
  });

  // Ширина виджета — единственное, что задаёт длину шкалы: панель шире — клеток
  // больше. Раньше их всегда было ровно 24, и полоска тонула в широкой рамке.
  function measurableDocument() {
    const original = global.document.createElement;
    global.document.createElement = (tag) => {
      const el = original(tag);
      // Шрифт-заглушка: каждое знакоместо шириной 8px.
      el.getBoundingClientRect = () => ({ width: String(el.textContent || "").length * 8 });
      return el;
    };
    return () => {
      global.document.createElement = original;
    };
  }

  test("шкала считается по ширине виджета", () => {
    const restore = measurableDocument();
    const widget = new WidgetTerminalGoal(item("terminal-goal"), makeContext("terminal"));
    widget.mount(makeEl("div"));
    restore();

    // 320px по 8px — 40 знакомест; скобки и « [50%]» съедают восемь.
    expect(widget.barEl.innerHTML.match(/[█░]/g)).toHaveLength(32);
    expect(widget.barEl.innerHTML).toContain("50%");
    widget.unmount();
  });

  test("на узкой панели шкала не вырождается в огрызок", () => {
    const restore = measurableDocument();
    const widget = new WidgetTerminalGoal(item("terminal-goal"), makeContext("terminal"));
    widget.mount(makeEl("div"));
    restore();

    widget.barEl.clientWidth = 40;
    widget.render();
    expect(widget.barEl.innerHTML.match(/[█░]/g).length).toBeGreaterThanOrEqual(6);
    widget.unmount();
  });
});

describe("WidgetTerminalChat", () => {
  test("монтируется и рисует сообщения", () => {
    const context = makeContext("terminal");
    const widget = new WidgetTerminalChat(item("terminal-chat"), context);
    widget.mount(makeEl("div"));

    expect(widget.windowEl).toBeTruthy();
    expect(widget.element.classList.contains("terminal-surface")).toBe(true);

    context.bus.emit(EVENT_TYPES.CHAT_MESSAGE, { user: "bob", message: "hi", badges: [] });
    expect(widget.messagesInner.children).toHaveLength(1);
    // Строка = приглашение + контейнер с временем, ником и текстом.
    const first = widget.messagesInner.children[0];
    expect(first.children[1].innerHTML).toContain("bob");

    widget.unmount();
  });

  test("приглашение стоит перед последним сообщением и переезжает к новому", () => {
    const context = makeContext("terminal");
    const widget = new WidgetTerminalChat(item("terminal-chat"), context);
    widget.mount(makeEl("div"));
    // Пока лог пуст, приглашение с кареткой висит внизу — виджет не пустой.
    expect(widget.promptEl.innerHTML).toContain("visitor@ose-chat");

    context.bus.emit(EVENT_TYPES.CHAT_MESSAGE, { user: "bob", message: "hi" });
    expect(widget.promptEl.style.display).toBe("none");
    expect(widget.messagesInner.children[0].children[0].className).toBe("terminal-prompt");

    context.bus.emit(EVENT_TYPES.CHAT_MESSAGE, { user: "ann", message: "yo" });
    const rows = widget.messagesInner.children;
    // Свежая строка читается как ввод, предыдущая осталась обычным логом.
    expect(rows[1].children[0].className).toBe("terminal-prompt");
    expect(rows[1].children[0].textContent).toContain("visitor@ose-chat");
    expect(rows[0].children.some((child) => child.className === "terminal-prompt")).toBe(false);

    widget.unmount();
  });

  test("держит лимит строк maxMessages", () => {
    const context = makeContext("terminal");
    const widget = new WidgetTerminalChat(item("terminal-chat", { config: { maxMessages: 2 } }), context);
    widget.mount(makeEl("div"));

    context.bus.emit(EVENT_TYPES.CHAT_MESSAGE, { user: "a", message: "1" });
    context.bus.emit(EVENT_TYPES.CHAT_MESSAGE, { user: "b", message: "2" });
    context.bus.emit(EVENT_TYPES.CHAT_MESSAGE, { user: "c", message: "3" });

    expect(widget.messagesInner.children).toHaveLength(2);
    widget.unmount();
  });

  test("под логом стоят приглашение и строка состояния", () => {
    const context = makeContext("terminal");
    const widget = new WidgetTerminalChat(item("terminal-chat"), context);
    widget.mount(makeEl("div"));

    expect(widget.promptEl.innerHTML).toContain("visitor@ose-chat");
    expect(widget.statusEl.innerHTML).toContain("[ONLINE]");
    expect(widget.statusEl.innerHTML).toContain("msgs 0");

    // Пока строка печатается, в строке состояния горит INSERT — как в vi.
    widget._updateStatus(true);
    expect(widget.statusEl.innerHTML).toContain("-- INSERT --");
    widget._updateStatus(false);
    expect(widget.statusEl.innerHTML).toContain("[ONLINE]");

    context.bus.emit(EVENT_TYPES.CHAT_MESSAGE, { user: "bob", message: "hi" });
    expect(widget.statusEl.innerHTML).toContain("msgs 1");

    widget.unmount();
  });

  test("скорость печати берётся из настроек: 0 — без печати", () => {
    const AlertTyping = require("../overlay/widgets/alert-typing");
    const spy = jest.spyOn(AlertTyping, "typeAlertText").mockImplementation(() => ({ stop() {} }));
    try {
      const context = makeContext("terminal");
      const widget = new WidgetTerminalChat(item("terminal-chat", { config: { typeMs: 0 } }), context);
      widget.mount(makeEl("div"));

      context.bus.emit(EVENT_TYPES.CHAT_MESSAGE, { user: "bob", message: "hi" });
      expect(spy).toHaveBeenCalledWith(expect.anything(), expect.objectContaining({ typeMs: 0 }));

      widget.unmount();
    } finally {
      spy.mockRestore();
    }
  });

  test("CRT-сканлайны снимаются тумблером", () => {
    const widget = new WidgetTerminalChat(
      item("terminal-chat", { config: { crt: false } }),
      makeContext("terminal"),
    );
    widget.mount(makeEl("div"));
    expect(widget.element.dataset.crt).toBe("off");

    widget.update({ config: { crt: true } });
    expect(widget.element.dataset.crt).toBe("on");
    widget.unmount();
  });

  test("CRT-шрифт — класс на корне окна", () => {
    const widget = new WidgetTerminalChat(
      item("terminal-chat", { config: { crtFont: true } }),
      makeContext("terminal"),
    );
    widget.mount(makeEl("div"));
    expect(widget.element.classList.contains("is-crt-font")).toBe(true);

    widget.update({ config: { crtFont: false } });
    expect(widget.element.classList.contains("is-crt-font")).toBe(false);
    widget.unmount();
  });

  test("если эфир быстрее печати, в статусе горит WARN", () => {
    // Печать не завершается, пока приходит следующее сообщение, — ровно тот
    // случай, ради которого статус меняется на WARN.
    const AlertTyping = require("../overlay/widgets/alert-typing");
    const spy = jest.spyOn(AlertTyping, "typeAlertText").mockImplementation(() => ({ stop() {} }));
    try {
      const context = makeContext("terminal");
      const widget = new WidgetTerminalChat(item("terminal-chat"), context);
      widget.mount(makeEl("div"));

      widget._typingActive = true;
      context.bus.emit(EVENT_TYPES.CHAT_MESSAGE, { user: "bob", message: "hi" });
      expect(widget.statusEl.innerHTML).toContain("[WARN]");

      widget.unmount();
    } finally {
      spy.mockRestore();
    }
  });

  test("не инициализируется на чужой теме", () => {
    const widget = new WidgetTerminalChat(item("terminal-chat"), makeContext("pixel"));
    widget.mount(makeEl("div"));
    expect(widget.windowEl).toBeNull();
    widget.unmount();
  });
});

describe("WidgetTerminalHoloAlert", () => {
  test("скрыт до алерта, затем печатает вывод команды", () => {
    const context = makeContext("terminal");
    const widget = new WidgetTerminalHoloAlert(item("terminal-holo-alert"), context);
    widget.mount(makeEl("div"));

    expect(widget.host).toBeTruthy();
    expect(widget.element.style.opacity).toBe("0");

    context.bus.emit(EVENT_TYPES.ALERT, { kind: "follow", user: "bob", durationMs: 5000 });
    expect(widget.element.style.opacity).toBe("1");
    expect(widget.host.children).toHaveLength(1);

    const card = widget.host.children[0];
    const tab = card.children[0];
    expect(tab.innerHTML).toContain("root@ose-alert");

    const body = card.children[1];
    const lines = body.children.map((row) => row.dataset.plain).join("\n");
    expect(lines).toContain("bob");
    expect(lines).toContain("sudo apt install follow");

    widget.unmount();
    expect(widget.host).toBeNull();
  });

  test("панель растягивается под длинный текст", () => {
    const context = makeContext("terminal");
    const widget = new WidgetTerminalHoloAlert(item("terminal-holo-alert"), context);
    widget.mount(makeEl("div"));

    context.bus.emit(EVENT_TYPES.ALERT, {
      kind: "donation",
      user: "bob",
      amount: 500,
      message: "Очень длинное сообщение, которое не влезает в одну строку",
      durationMs: 5000,
    });

    const card = widget.host.children[0];
    // В моке нет раскладки: высоту содержимого задаём сами, как её отдал бы браузер.
    card.scrollHeight = 420;
    widget._prepareHeight(card);
    expect(parseInt(widget.element.style.height, 10)).toBeGreaterThanOrEqual(420);

    // Замер идёт по полному тексту, а печати ещё нет: строки снова пустые,
    // иначе весь ответ показался бы сразу.
    const body = card.children[1];
    expect(body.children.every((row) => row.innerHTML === "")).toBe(true);

    // Каждый снимок состояния заново ставит процентную высоту — панель
    // не должна из-за этого сжиматься обратно.
    widget.update({});
    expect(parseInt(widget.element.style.height, 10)).toBeGreaterThanOrEqual(420);

    widget.unmount();
  });

  test("печатает строки и оставляет мигающую каретку", () => {
    jest.useFakeTimers();
    try {
      const context = makeContext("terminal");
      const widget = new WidgetTerminalHoloAlert(item("terminal-holo-alert"), context);
      widget.mount(makeEl("div"));

      context.bus.emit(EVENT_TYPES.ALERT, {
        kind: "donation",
        user: "bob",
        amount: 500,
        message: "привет",
        durationMs: 5000,
      });
      jest.advanceTimersByTime(3000);

      const card = widget.host.children[0];
      const body = card.children[1];
      const last = body.children[body.children.length - 1];
      expect(last.children.some((child) => child.className === "terminal-type-caret")).toBe(true);

      widget.unmount();
    } finally {
      jest.useRealTimers();
    }
  });

  test("typeMs: 0 показывает вывод сразу, без печати", () => {
    const context = makeContext("terminal");
    const widget = new WidgetTerminalHoloAlert(
      item("terminal-holo-alert", { config: { typeMs: 0 } }),
      context,
    );
    widget.mount(makeEl("div"));

    context.bus.emit(EVENT_TYPES.ALERT, { kind: "follow", user: "bob", durationMs: 5000 });
    const card = widget.host.children[0];
    const body = card.children[1];
    expect(body.children.every((row) => row.innerHTML === row.dataset.html)).toBe(true);

    widget.unmount();
  });

  test("строка состояния показывает печать и exit 0", () => {
    const context = makeContext("terminal");
    const widget = new WidgetTerminalHoloAlert(item("terminal-holo-alert"), context);
    widget.mount(makeEl("div"));

    context.bus.emit(EVENT_TYPES.ALERT, { kind: "follow", user: "bob", durationMs: 5000 });
    const card = widget.host.children[0];
    const status = card.children[2];
    expect(status.className).toBe("terminal-status");
    expect(status.innerHTML).toContain("-- INSERT --");
    widget.unmount();
  });

  test("после печати строка состояния показывает exit 0", () => {
    const context = makeContext("terminal");
    const widget = new WidgetTerminalHoloAlert(
      item("terminal-holo-alert", { config: { typeMs: 0 } }),
      context,
    );
    widget.mount(makeEl("div"));

    context.bus.emit(EVENT_TYPES.ALERT, { kind: "follow", user: "bob", durationMs: 5000 });
    const status = widget.host.children[0].children[2];
    expect(status.innerHTML).toContain("exit 0");
    widget.unmount();
  });

  test("команда печатается после приглашения", () => {
    const context = makeContext("terminal");
    const widget = new WidgetTerminalHoloAlert(item("terminal-holo-alert"), context);
    widget.mount(makeEl("div"));

    context.bus.emit(EVENT_TYPES.ALERT, { kind: "follow", user: "bob", durationMs: 5000 });
    const body = widget.host.children[0].children[1];
    const prompt = body.children[0].children[0];
    expect(prompt.className).toBe("terminal-prompt");
    expect(prompt.textContent).toContain("visitor@ose-alert");
    widget.unmount();
  });

  test("не инициализируется на чужой теме", () => {
    const widget = new WidgetTerminalHoloAlert(item("terminal-holo-alert"), makeContext("sf"));
    widget.mount(makeEl("div"));
    expect(widget.host).toBeNull();
    widget.unmount();
  });
});

describe("WidgetTerminalSysinfo", () => {
  function sysinfoContext() {
    const context = makeContext("terminal");
    context.state.stats = { followerCount: 1500, subscriberCount: 7 };
    context.state.sessionDonations = { count: 3, amount: 1500, currency: "RUB" };
    context.state.topDonation = { user: "big_fan", amount: 1000, currency: "RUB" };
    return context;
  }

  // Строки панели: 0 — заголовок, 1 — разделитель, дальше по одной на метрику.
  const rowAt = (widget, index) => widget.rowsEl.children[index];
  const valueAt = (widget, index) => rowAt(widget, index).children[1];

  test("показывает сводку стрима строками neofetch", () => {
    const widget = new WidgetTerminalSysinfo(item("terminal-sysinfo"), sysinfoContext());
    widget.mount(makeEl("div"));

    expect(widget.windowEl).toBeTruthy();
    expect(widget.titleEl.textContent).toBe("sysinfo.title");
    expect(rowAt(widget, 0).textContent).toBe("ose@terminal");
    expect(rowAt(widget, 3).children[0].textContent).toBe("sysinfo.followers");
    expect(valueAt(widget, 3).innerHTML).toBe("1500");
    expect(valueAt(widget, 4).innerHTML).toBe("7");
    expect(valueAt(widget, 5).innerHTML).toContain("1500");
    expect(valueAt(widget, 6).innerHTML).toContain("big_fan");
    expect(valueAt(widget, 7).innerHTML).toContain("50%");
    // Шкала короткая: пять клеток рядом с процентом, а не полоса во всю панель.
    expect(valueAt(widget, 7).innerHTML.match(/[█░]/g)).toHaveLength(5);
    widget.unmount();
  });

  test("счётчик сообщений растёт без перерисовки панели", () => {
    const context = sysinfoContext();
    const widget = new WidgetTerminalSysinfo(item("terminal-sysinfo"), context);
    widget.mount(makeEl("div"));
    const rows = widget.rowsEl.children.length;

    context.bus.emit(EVENT_TYPES.CHAT_MESSAGE, { user: "bob", message: "hi" });
    expect(widget.chatValueEl.textContent).toBe("1");
    expect(widget.rowsEl.children.length).toBe(rows);
    widget.unmount();
  });

  test("цель пересчитывается по событию", () => {
    const context = sysinfoContext();
    const widget = new WidgetTerminalSysinfo(item("terminal-sysinfo"), context);
    widget.mount(makeEl("div"));

    context.state.goal = { title: "Новая", current: 3, target: 4, currency: "RUB" };
    context.bus.emit(EVENT_TYPES.GOAL_UPDATE, context.state.goal);
    expect(valueAt(widget, 7).innerHTML).toContain("75%");
    widget.unmount();
  });

  test("чужая валюта в донатах — отдельным слагаемым", () => {
    const context = sysinfoContext();
    context.state.sessionDonations = {
      count: 2,
      amount: 500,
      currency: "RUB",
      unconverted: [{ amount: 5, currency: "USD" }],
    };
    const widget = new WidgetTerminalSysinfo(item("terminal-sysinfo"), context);
    widget.mount(makeEl("div"));

    const donated = valueAt(widget, 5).innerHTML;
    expect(donated).toContain("500");
    expect(donated).toContain("+ 5 USD");
    widget.unmount();
  });

  test("аптайм идёт дальше суток", () => {
    const context = sysinfoContext();
    const widget = new WidgetTerminalSysinfo(item("terminal-sysinfo"), context);
    widget.mount(makeEl("div"));

    widget._startedAt = Date.now() - (86400 + 3600) * 1000;
    widget._render();
    expect(valueAt(widget, 2).innerHTML).toBe("1d 01h");
    widget.unmount();
  });

  test("аптайм и часы тикают без событий", () => {
    jest.useFakeTimers();
    try {
      const widget = new WidgetTerminalSysinfo(item("terminal-sysinfo"), sysinfoContext());
      widget.mount(makeEl("div"));
      const spy = jest.spyOn(widget, "_render");

      jest.advanceTimersByTime(30000);
      expect(spy).toHaveBeenCalled();
      widget.unmount();
    } finally {
      jest.useRealTimers();
    }
  });

  test("ключи добиваются пробелами до колонки", () => {
    const context = sysinfoContext();
    // В реальном словаре ключи короткие — воспроизводим именно этот случай.
    context.t = (key) => (key === "sysinfo.followers" ? "followers" : key);
    const widget = new WidgetTerminalSysinfo(item("terminal-sysinfo"), context);
    widget.mount(makeEl("div"));

    const key = rowAt(widget, 3).children[0].textContent;
    expect(key).toBe("followers".padEnd(12));
    expect(key.endsWith("   ")).toBe(true);
    widget.unmount();
  });

  test("у коротких ключей (chat, uptime) тоже есть отступ", () => {
    const context = sysinfoContext();
    context.t = (key) => key.replace("sysinfo.", "");
    const widget = new WidgetTerminalSysinfo(item("terminal-sysinfo"), context);
    widget.mount(makeEl("div"));

    // uptime — 2-я строка, chat — последняя: оба короткие и оба добиты пробелами.
    expect(rowAt(widget, 2).children[0].textContent).toBe("uptime".padEnd(12));
    const chatRow = rowAt(widget, 8);
    expect(chatRow.children[0].textContent).toBe("chat".padEnd(12));
    expect(chatRow.children[1].innerHTML).toBe("0");
    widget.unmount();
  });

  test("направление перспективы разворачивает наклон", () => {
    const left = new WidgetTerminalSysinfo(
      item("terminal-sysinfo", { config: { perspective: 100, perspectiveDirection: "left" } }),
      sysinfoContext(),
    );
    left.mount(makeEl("div"));
    const right = new WidgetTerminalSysinfo(
      item("terminal-sysinfo", { config: { perspective: 100, perspectiveDirection: "right" } }),
      sysinfoContext(),
    );
    right.mount(makeEl("div"));

    expect(left._tilt).toContain("rotateY(-15deg)");
    expect(right._tilt).toContain("rotateY(15deg)");
    left.unmount();
    right.unmount();
  });

  test("CRT-тумблер снимает сканлайны", () => {
    const widget = new WidgetTerminalSysinfo(
      item("terminal-sysinfo", { config: { crt: false } }),
      sysinfoContext(),
    );
    widget.mount(makeEl("div"));
    expect(widget.element.dataset.crt).toBe("off");
    widget.unmount();
  });

  test("не инициализируется на чужой теме", () => {
    const widget = new WidgetTerminalSysinfo(item("terminal-sysinfo"), makeContext("sf"));
    widget.mount(makeEl("div"));
    expect(widget.windowEl).toBeNull();
    widget.unmount();
  });
});

describe("WidgetTerminalRecent", () => {
  function recentContext() {
    const context = makeContext("terminal");
    const now = Date.now();
    context.state.recentEvents = [
      { at: now, kind: "follow", user: "bob" },
      { at: now - 60000, kind: "donation", user: "ann", amount: 500 },
    ];
    return context;
  }

  test("рисует строки журнала с тегом и временем", () => {
    const widget = new WidgetTerminalRecent(item("terminal-recent"), recentContext());
    widget.mount(makeEl("div"));

    expect(widget.windowEl).toBeTruthy();
    expect(widget.listEl.children).toHaveLength(2);
    const row = widget.listEl.children[0];
    expect(row.innerHTML).toContain("[FOLLOW]");
    expect(row.innerHTML).toContain("recent.follow");
    expect(row.innerHTML).toMatch(/\[\d{2}:\d{2}\]/);
    expect(widget.statusEl.innerHTML).toContain("[ONLINE]");
    widget.unmount();
  });

  test("пустой лог подсказывает, что событий ещё не было", () => {
    const context = makeContext("terminal");
    context.state.recentEvents = [];
    const widget = new WidgetTerminalRecent(
      item("terminal-recent", { config: { crtFont: true } }),
      context,
    );
    widget.mount(makeEl("div"));

    expect(widget.listEl.children[0].className).toBe("terminal-log__empty");
    expect(widget.element.classList.contains("is-crt-font")).toBe(true);
    widget.unmount();
  });

  test("не инициализируется на чужой теме", () => {
    const widget = new WidgetTerminalRecent(item("terminal-recent"), makeContext("sf"));
    widget.mount(makeEl("div"));
    expect(widget.windowEl).toBeNull();
    widget.unmount();
  });
});

describe("WidgetTerminalTicker", () => {
  test("строка журнала: тег латиницей и разделитель", () => {
    const widget = new WidgetTerminalTicker(item("terminal-ticker"), makeContext("terminal"));
    const el = widget._itemEl({ kind: "follow", tag: "Фолловер", text: "bob" });

    expect(el.classList.contains("ticker__item--term")).toBe(true);
    expect(el.children[0].textContent).toBe("[FOLLOW]");
    expect(el.children[2].textContent).toBe("|");
  });

  test("CRT-шрифт и сканлайны — классы на корне", () => {
    const widget = new WidgetTerminalTicker(
      item("terminal-ticker", { config: { crtFont: true, crt: false } }),
      makeContext("terminal"),
    );
    widget.element = makeEl("div");
    widget._applyLook();

    expect(widget.element.classList.contains("is-crt-font")).toBe(true);
    expect(widget.element.classList.contains("is-crt-off")).toBe(true);
  });

  test("не строит DOM на чужой теме", () => {
    const widget = new WidgetTerminalTicker(item("terminal-ticker"), makeContext("sf"));
    widget.onMount();
    expect(widget.frameEl).toBeUndefined();
  });
});

describe("WidgetManager — изоляция виджетов Terminal", () => {
  test("не создаёт terminal-виджеты, пока тема не terminal", () => {
    const root = makeEl("div");
    const context = makeContext("pixel");
    const manager = new WidgetManager(root, {
      shouldMount: (inst) => (!inst.type.startsWith("terminal-") ? true : context.theme === "terminal"),
      resolveRenderType: (inst) => (inst.type === "terminal-cube" ? "canvas" : "2d"),
      context,
    });
    manager.register("terminal-cube", WidgetTerminalCube);
    manager.register("terminal-goal", WidgetTerminalGoal);
    manager.register("terminal-chat", WidgetTerminalChat);
    manager.register("terminal-holo-alert", WidgetTerminalHoloAlert);

    const layout = [
      item("terminal-cube", { renderType: "canvas" }),
      item("terminal-goal"),
      item("terminal-chat"),
      item("terminal-holo-alert"),
    ];

    manager.syncLayout(layout);
    expect(manager.size).toBe(0);

    context.theme = "terminal";
    manager.syncLayout(layout);
    expect(manager.size).toBe(4);

    context.theme = "sf";
    manager.syncLayout(layout);
    expect(manager.size).toBe(0);
  });
});
