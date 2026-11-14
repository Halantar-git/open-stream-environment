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
const GoalHypeWidget = require("../overlay/widgets/goal-hype-widget");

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

function makeContext(goal, train) {
  return {
    bus: new EventBus(),
    EVENT_TYPES,
    state: { goal, hypeTrain: train },
    escapeHtml: (value) => String(value),
    formatMoney: (value) => String(value),
    currencySymbol: (value) => String(value),
    t: (key, vars) => (vars ? `${key}:${JSON.stringify(vars)}` : key),
    readCssVar: () => "",
  };
}

function item(config = {}) {
  return {
    id: "combo",
    type: "goal-hype",
    x: 0,
    y: 0,
    w: 32,
    h: 8,
    z: 0,
    visible: true,
    config,
    renderType: "2d",
  };
}

const GOAL = { title: "Новый ПК", current: 2500, target: 10000, currency: "RUB" };

function train(overrides = {}) {
  return {
    active: true,
    ended: false,
    level: 4,
    total: 3600,
    progress: 2500,
    goal: 5000,
    expiresAt: new Date(Date.now() + 65_000).toISOString(),
    topContributions: [{ type: "bits", user_name: "fan", value: 1500 }],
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

describe("GoalHypeWidget", () => {
  test("без поезда показывает цель", () => {
    const widget = new GoalHypeWidget(item(), makeContext(GOAL, null));
    widget.mount(makeEl("div"));

    expect(widget.host.innerHTML).toContain("Новый ПК");
    expect(widget.host.innerHTML).toContain("2500");
    expect(widget.host.innerHTML).toContain("10000");
    // 2500 из 10000 — четверть шкалы.
    expect(widget.host.innerHTML).toContain("width:25%");
    expect(widget.host.innerHTML).not.toContain("hypeTrain.title");
    widget.unmount();
  });

  test("на время поезда переключается на уровень и возвращается к цели", () => {
    const context = makeContext(GOAL, null);
    const widget = new GoalHypeWidget(item(), context);
    widget.mount(makeEl("div"));

    context.state.hypeTrain = train();
    context.bus.emit(EVENT_TYPES.HYPE_TRAIN_UPDATE, context.state.hypeTrain);

    expect(widget.host.innerHTML).toContain("hypeTrain.title");
    expect(widget.host.innerHTML).toContain('"level":4');
    expect(widget.host.innerHTML).toContain("width:50%");
    expect(widget.host.innerHTML).toContain("1:05");
    expect(widget.host.innerHTML).not.toContain("Новый ПК");

    // Конец поезда — снова цель, без перезагрузки виджета.
    context.state.hypeTrain = { active: false, ended: true };
    context.bus.emit(EVENT_TYPES.HYPE_TRAIN_UPDATE, context.state.hypeTrain);
    expect(widget.host.innerHTML).toContain("Новый ПК");
    expect(widget.host.innerHTML).not.toContain("hypeTrain.title");
    widget.unmount();
  });

  test("цель обновляется по GOAL_UPDATE", () => {
    const context = makeContext(GOAL, null);
    const widget = new GoalHypeWidget(item(), context);
    widget.mount(makeEl("div"));

    context.state.goal = { title: "Ремонт", current: 5000, target: 5000, currency: "RUB" };
    context.bus.emit(EVENT_TYPES.GOAL_UPDATE, context.state.goal);

    expect(widget.host.innerHTML).toContain("Ремонт");
    expect(widget.host.innerHTML).toContain("width:100%");
    widget.unmount();
  });

  test("таймер и топ поезда выключаются в инспекторе", () => {
    const widget = new GoalHypeWidget(
      item({ showTimer: false, showTop: false, showBackground: false }),
      makeContext(GOAL, train()),
    );
    widget.mount(makeEl("div"));

    expect(widget.timeEl.textContent).toBe("");
    expect(widget.host.innerHTML).not.toContain("hypeTrain.top");
    expect(widget.host.classList.contains("widget-goal--no-bg")).toBe(true);
    widget.unmount();
  });

  test("в теме Terminal полоска символьная и у цели, и у поезда", () => {
    const context = makeContext(GOAL, train());
    context.activeThemeId = "terminal";
    const widget = new GoalHypeWidget(item(), context);
    widget.mount(makeEl("div"));

    // Режим поезда — та же терминальная шкала, что у терминальной цели.
    expect(widget.host.innerHTML).toContain("goal-bar__terminal");
    expect(widget.host.innerHTML).toContain("░");
    expect(widget.host.innerHTML).not.toContain("md-linear-progress");

    // Конец поезда возвращает цель и не меняет вид шкалы.
    context.state.hypeTrain = { active: false, ended: true };
    context.bus.emit(EVENT_TYPES.HYPE_TRAIN_UPDATE, context.state.hypeTrain);
    expect(widget.host.innerHTML).toContain("Новый ПК");
    expect(widget.host.innerHTML).toContain("goal-bar__terminal");
    widget.unmount();
  });

  test("в теме Elite шкала сегментная, как у основного goalbar", () => {
    const context = makeContext(GOAL, null);
    context.activeThemeId = "elite";
    const widget = new GoalHypeWidget(item(), context);
    widget.mount(makeEl("div"));

    expect(widget.host.innerHTML).toContain("widget-goal__segments");
    expect(widget.host.innerHTML.match(/widget-goal__seg"/g)).toHaveLength(10);
    expect(widget.host.innerHTML).not.toContain("md-linear-progress");
    widget.unmount();
  });

  test("наклон разворачивается по направлению", () => {
    const widget = new GoalHypeWidget(
      item({ perspective: 100, perspectiveDirection: "right" }),
      makeContext(GOAL, null),
    );
    widget.mount(makeEl("div"));

    expect(widget._tilt).toContain("rotateY(15deg)");
    widget.update({ config: { perspectiveDirection: "down" } });
    expect(widget._tilt).toContain("rotateX(-15deg)");
    widget.unmount();
  });
});
