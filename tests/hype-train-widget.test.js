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

const EventBus = require("../overlay/event-bus");
const { EVENT_TYPES } = require("../shared/events");
const HypeTrainWidget = require("../overlay/widgets/hype-train-widget");

function makeEl(tag) {
  const classSet = new Set();
  return {
    tagName: (tag || "div").toUpperCase(),
    className: "",
    dataset: {},
    style: {},
    classList: {
      add: (...names) => names.forEach((name) => classSet.add(name)),
      remove: (...names) => names.forEach((name) => classSet.delete(name)),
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
    children: [],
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
    remove() {},
    addEventListener() {},
    removeEventListener() {},
    querySelector(selector) {
      this._queries = this._queries || {};
      if (!this._queries[selector]) this._queries[selector] = makeEl("span");
      return this._queries[selector];
    },
  };
}

function makeContext(train) {
  return {
    bus: new EventBus(),
    EVENT_TYPES,
    state: { hypeTrain: train },
    escapeHtml: (value) => String(value),
    formatMoney: (value) => String(value),
    t: (key, vars) => (vars ? `${key}:${JSON.stringify(vars)}` : key),
    readCssVar: () => "",
  };
}

function item(config = {}) {
  return {
    id: "hype",
    type: "hype-train",
    x: 0,
    y: 0,
    w: 30,
    h: 8,
    z: 0,
    visible: true,
    config,
    renderType: "2d",
  };
}

function activeTrain(overrides = {}) {
  return {
    active: true,
    ended: false,
    level: 3,
    total: 2400,
    progress: 2500,
    goal: 5000,
    expiresAt: new Date(Date.now() + 65_000).toISOString(),
    topContributions: [
      { type: "bits", user_name: "fan", value: 900 },
      { type: "subscription", user_name: "big_fan", value: 1500 },
    ],
    ...overrides,
  };
}

let savedDocument;

beforeEach(() => {
  savedDocument = global.document;
  global.document = {
    createElement: (tag) => makeEl(tag),
    addEventListener() {},
    removeEventListener() {},
  };
  jest.useFakeTimers();
  jest.setSystemTime(new Date("2026-01-01T00:00:00Z"));
});

afterEach(() => {
  global.document = savedDocument;
  jest.useRealTimers();
});

describe("HypeTrainWidget", () => {
  test("показывает уровень, шкалу, таймер и лучший вклад", () => {
    const widget = new HypeTrainWidget(item(), makeContext(activeTrain()));
    widget.mount(makeEl("div"));

    expect(widget.element.style.opacity).toBe("1");
    expect(widget.host.innerHTML).toContain("hypeTrain.title");
    expect(widget.host.innerHTML).toContain('"level":3');
    // 2500 из 5000 — половина шкалы.
    expect(widget.host.innerHTML).toContain("width:50%");
    // Лучший вклад берётся по значению, а не по порядку списка.
    expect(widget.host.innerHTML).toContain("big_fan");
    expect(widget.host.innerHTML).toContain('"value":"1500"');
    expect(widget.host.innerHTML).toContain("1:05");
    widget.unmount();
  });

  test("без поезда виджет не занимает места и очищает разметку", () => {
    const widget = new HypeTrainWidget(item(), makeContext(null));
    widget.mount(makeEl("div"));

    expect(widget.element.style.opacity).toBe("0");
    expect(widget.host.innerHTML).toBe("");
    widget.unmount();
  });

  test("обновляется по HYPE_TRAIN_UPDATE", () => {
    const context = makeContext(null);
    const widget = new HypeTrainWidget(item(), context);
    widget.mount(makeEl("div"));

    context.state.hypeTrain = activeTrain({ level: 5, progress: 4000, goal: 8000 });
    context.bus.emit(EVENT_TYPES.HYPE_TRAIN_UPDATE, context.state.hypeTrain);

    expect(widget.element.style.opacity).toBe("1");
    expect(widget.host.innerHTML).toContain('"level":5');
    expect(widget.host.innerHTML).toContain("width:50%");
    widget.unmount();
  });

  test("таймер и топ можно выключить в инспекторе", () => {
    const widget = new HypeTrainWidget(
      item({ showTimer: false, showTop: false, showBackground: false }),
      makeContext(activeTrain()),
    );
    widget.mount(makeEl("div"));

    expect(widget.timeEl.textContent).toBe("");
    expect(widget.host.innerHTML).not.toContain("hypeTrain.top");
    expect(widget.host.classList.contains("widget-goal--no-bg")).toBe(true);
    widget.unmount();
  });

  test("шкала не выходит за 100%", () => {
    const widget = new HypeTrainWidget(item(), makeContext(activeTrain({ progress: 9000, goal: 5000 })));
    widget.mount(makeEl("div"));

    expect(widget.host.innerHTML).toContain("width:100%");
    widget.unmount();
  });

  test("в теме Terminal полоска символьная, как у терминальной цели", () => {
    const context = makeContext(activeTrain());
    context.activeThemeId = "terminal";
    const widget = new HypeTrainWidget(item(), context);
    widget.mount(makeEl("div"));

    expect(widget.host.innerHTML).toContain("goal-bar__terminal");
    expect(widget.host.innerHTML).toContain("█");
    expect(widget.host.innerHTML).toContain("░");
    expect(widget.host.innerHTML).not.toContain("md-linear-progress");
    widget.unmount();
  });

  test("в теме Elite полоска сегментная, как у goalbar", () => {
    const context = makeContext(activeTrain());
    context.activeThemeId = "elite";
    const widget = new HypeTrainWidget(item(), context);
    widget.mount(makeEl("div"));

    expect(widget.host.innerHTML).toContain("widget-goal__segments");
    expect(widget.host.innerHTML.match(/widget-goal__seg"/g)).toHaveLength(10);
    expect(widget.host.innerHTML).not.toContain("md-linear-progress");
    widget.unmount();
  });

  test("наклон разворачивается по выбранному направлению", () => {
    const widget = new HypeTrainWidget(
      item({ perspective: 100, perspectiveDirection: "right" }),
      makeContext(activeTrain()),
    );
    widget.mount(makeEl("div"));

    expect(widget._tilt).toContain("rotateY(15deg)");
    expect(widget._tilt).toContain("rotateX(3deg)");

    // Смена направления в инспекторе переставляет наклон без пересборки.
    widget.update({ config: { perspectiveDirection: "up" } });
    expect(widget._tilt).toContain("rotateY(0deg)");
    expect(widget._tilt).toContain("rotateX(15deg)");
    widget.unmount();
  });

  test("без перспективы наклона нет", () => {
    const widget = new HypeTrainWidget(item({ perspective: 0 }), makeContext(activeTrain()));
    widget.mount(makeEl("div"));

    expect(widget.element.style.transform).toBe("");
    widget.unmount();
  });
});
