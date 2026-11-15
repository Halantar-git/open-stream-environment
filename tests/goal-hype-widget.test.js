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
const GoalWidget = require("../overlay/widgets/goal-widget");
const TerminalGoal = require("../overlay/widgets/terminal-goal-widget");
const GrimHexGoal = require("../overlay/widgets/grimhex-goal-widget");
const TesoGoal = require("../overlay/widgets/teso-goal-widget");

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
  };
}

function makeContext(goal, train, theme = "elite") {
  return {
    bus: new EventBus(),
    EVENT_TYPES,
    activeThemeId: theme,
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
    topContributions: [],
    ...overrides,
  };
}

// Подставная цель: настоящие тематические виджеты рисуют canvas/SVG, а здесь
// важно лишь то, какие данные им передаёт комбо.
class FakeGoal {
  static instances = [];

  constructor(config, context) {
    this.config = { ...config.config };
    this.context = context;
    this.updated = 0;
    FakeGoal.instances.push(this);
  }

  mount() {}

  update({ config }) {
    this.updated += 1;
    Object.assign(this.config, config);
  }

  render() {}

  unmount() {}
}

let savedDocument;

beforeEach(() => {
  savedDocument = global.document;
  global.document = {
    createElement: (tag) => makeEl(tag),
    addEventListener() {},
    removeEventListener() {},
  };
  FakeGoal.instances = [];
  jest.useFakeTimers();
  jest.setSystemTime(new Date("2026-01-01T00:00:00Z"));
});

afterEach(() => {
  global.document = savedDocument;
  jest.useRealTimers();
});

describe("GoalHypeWidget", () => {
  test("выбирает цель темы: Terminal, Grim HEX и Material You", () => {
    expect(new GoalHypeWidget(item(), makeContext(GOAL, null, "terminal"))._goalClass()).toBe(
      TerminalGoal,
    );
    expect(new GoalHypeWidget(item(), makeContext(GOAL, null, "grimhex"))._goalClass()).toBe(
      GrimHexGoal,
    );
    // Тема без своей цели — обычная панель с сегментной шкалой Elite.
    expect(new GoalHypeWidget(item(), makeContext(GOAL, null, "elite"))._goalClass()).toBe(
      GoalWidget,
    );
  });

  test("в 3D-режиме берёт цель из активного набора темы", () => {
    // Тема 2D — Material You, но в её 3D-наборе включена цель TESO: зритель
    // видит именно её, значит и комбо должно надеть то же оформление.
    const context = makeContext(GOAL, null, "nebula");
    context.enable3d = true;
    context.threeDWidgets = ["teso-goal", "teso-chat"];
    const widget = new GoalHypeWidget(item(), context);

    expect(widget._goalType()).toBe("teso-goal");
    expect(widget._goalClass()).toBe(TesoGoal);
  });

  test("цель из 3D-набора получает своё семейство темы", () => {
    const context = makeContext(GOAL, null, "nebula");
    context.enable3d = true;
    context.threeDWidgets = ["teso-goal"];
    const widget = new GoalHypeWidget(item(), context);
    widget._goalClass = () => FakeGoal;
    widget.mount(makeEl("div"));

    // Иначе \(this.theme !== "teso-seal"\) в самой цели не дал бы ей собраться.
    expect(widget.renderer.context.theme).toBe("teso-seal");
    widget.unmount();
  });

  test("без 3D-набора остаётся цель темы", () => {
    const widget = new GoalHypeWidget(item(), makeContext(GOAL, null, "terminal"));
    expect(widget._goalType()).toBe("terminal-goal");
    expect(widget._goalClass()).toBe(TerminalGoal);
  });

  test("жёсткий context.theme не перебивает активную тему", () => {
    // В оверлее у виджетов без своей темы `context.theme` — общий fallback
    // «nebula»; тему раскладки задаёт только activeThemeId.
    const context = makeContext(GOAL, null, "terminal");
    context.theme = "nebula";
    const widget = new GoalHypeWidget(item(), context);
    expect(widget._goalClass()).toBe(TerminalGoal);
  });

  test("пересобирает цель при смене темы", () => {
    const context = makeContext(GOAL, null, "terminal");
    const widget = new GoalHypeWidget(item(), context);
    widget._goalClass = () => FakeGoal;
    widget.mount(makeEl("div"));
    expect(widget.renderer.context.theme).toBe("terminal");

    context.activeThemeId = "grimhex";
    widget.update({});

    expect(widget.renderer.context.theme).toBe("grimhex");
    expect(widget._activeGoalType).toBe("grimhex-goal");
    widget.unmount();
  });

  test("без поезда отдаёт цели реальную цель", () => {
    const widget = new GoalHypeWidget(item(), makeContext(GOAL, null, "elite"));
    widget._goalClass = () => FakeGoal;
    widget.mount(makeEl("div"));

    const goal = widget.renderer.context.state.goal;
    expect(goal.title).toBe("Новый ПК");
    expect(goal.current).toBe(2500);
    expect(goal.target).toBe(10000);
    widget.unmount();
  });

  test("на время поезда подменяет данные цели и возвращает их обратно", () => {
    const context = makeContext(GOAL, train(), "elite");
    const widget = new GoalHypeWidget(item(), context);
    widget._goalClass = () => FakeGoal;
    widget.mount(makeEl("div"));

    const goal = widget.renderer.context.state.goal;
    expect(goal.title).toContain("hypeTrain.title");
    expect(goal.title).toContain("hypeTrain.level");
    expect(goal.current).toBe(2500);
    expect(goal.target).toBe(5000);
    // У поезда процент тоже смотрит на тумблер: раньше он включался принудительно
    // и выключить его было нельзя.
    expect(widget.renderer.config.showPercentage).toBe(false);

    // Конец поезда — снова цель, без пересоздания виджета.
    context.state.hypeTrain = { active: false, ended: true };
    context.bus.emit(EVENT_TYPES.HYPE_TRAIN_UPDATE, context.state.hypeTrain);
    expect(widget.renderer.context.state.goal.title).toBe("Новый ПК");
    widget.unmount();
  });

  test("тумблер процента работает и в цели, и в поезде", () => {
    const context = makeContext(GOAL, train(), "elite");
    const widget = new GoalHypeWidget(item({ showPercentage: true }), context);
    widget._goalClass = () => FakeGoal;
    widget.mount(makeEl("div"));
    expect(widget.renderer.config.showPercentage).toBe(true);

    // Выключили в инспекторе — процент ушёл и у поезда, и у цели.
    widget.update({ config: { showPercentage: false } });
    expect(widget.renderer.config.showPercentage).toBe(false);

    context.state.hypeTrain = { active: false, ended: true };
    context.bus.emit(EVENT_TYPES.HYPE_TRAIN_UPDATE, context.state.hypeTrain);
    expect(widget.renderer.config.showPercentage).toBe(false);

    widget.update({ config: { showPercentage: true } });
    expect(widget.renderer.config.showPercentage).toBe(true);
    widget.unmount();
  });

  test("таймер поезда дописывается в заголовок и выключается в инспекторе", () => {
    const withTimer = new GoalHypeWidget(item(), makeContext(GOAL, train(), "elite"));
    withTimer._goalClass = () => FakeGoal;
    withTimer.mount(makeEl("div"));
    expect(withTimer.renderer.context.state.goal.title).toContain("1:05");

    const withoutTimer = new GoalHypeWidget(
      item({ showTimer: false }),
      makeContext(GOAL, train(), "elite"),
    );
    withoutTimer._goalClass = () => FakeGoal;
    withoutTimer.mount(makeEl("div"));
    expect(withoutTimer.renderer.context.state.goal.title).not.toContain("1:05");
    withTimer.unmount();
    withoutTimer.unmount();
  });

  test("настройки уходят вложенной цели без второго наклона", () => {
    const widget = new GoalHypeWidget(item({ perspective: 100 }), makeContext(GOAL, null, "elite"));
    widget._goalClass = () => FakeGoal;
    widget.mount(makeEl("div"));

    expect(widget._tilt).toContain("rotateY(-15deg)");
    expect(widget.renderer.config.perspective).toBe(0);

    widget.update({ config: { showBackground: false } });
    expect(widget.renderer.config.showBackground).toBe(false);
    expect(widget.renderer.updated).toBeGreaterThan(0);
    widget.unmount();
  });
});
