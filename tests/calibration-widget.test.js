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
  Калибровочная карточка: содержимое должно быть точным и не зависеть от темы.
  Проверяем, что на месте все четыре блока и что опорные цвета полного и
  ограниченного диапазона действительно разные — иначе проверять нечего.
*/

const WidgetCalibration = require("../overlay/widgets/calibration-widget");
const Catalog = require("../shared/widget-catalog");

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

function mount() {
  const parent = makeEl("div");
  const widget = new WidgetCalibration(
    {
      id: "cal",
      type: "calibration",
      x: 0,
      y: 0,
      w: 30,
      h: 30,
      z: 0,
      visible: true,
      config: {},
    },
    { state: {} },
  );
  widget.mount(parent);
  return widget;
}

let savedDocument;

beforeEach(() => {
  savedDocument = global.document;
  global.document = { createElement: (tag) => makeEl(tag) };
});

afterEach(() => {
  global.document = savedDocument;
});

describe("калибровочная карточка", () => {
  test("рисует четыре блока: прозрачность, цветность, уровни и яркость", () => {
    const widget = mount();
    const html = widget.host.innerHTML;

    expect(html).toContain("widget-calib__checker");
    expect(html).toContain("ALPHA");
    expect(html).toContain("CHROMA");
    expect(html).toContain("LEVELS");
    expect(html).toContain("LUMA");
    expect(html).toContain("widget-calib__ramp");
  });

  test("опорные уровни полного и ограниченного диапазона на месте", () => {
    const widget = mount();
    const html = widget.host.innerHTML;

    // 0 и 255 — полный диапазон, 16 и 235 — ограниченный.
    expect(html).toContain("background:#000000");
    expect(html).toContain("background:#101010");
    expect(html).toContain("background:#ebebeb");
    expect(html).toContain("background:#ffffff");
    // Чистые каналы для проверки 4:2:0.
    for (const color of ["#ff0000", "#00ff00", "#0000ff", "#ffff00"]) {
      expect(html).toContain(`background:${color}`);
    }
  });

  test("шкала яркости — восемь ступеней от чёрного к белому", () => {
    const widget = mount();
    const html = widget.host.innerHTML;
    // Четыре плашки цветности + четыре уровня + восемь ступеней.
    const cells = html.match(/<i style="background:#/g) || [];
    expect(cells.length).toBe(16);
    expect(html).toContain("background:#000000");
    expect(html).toContain("background:#ffffff");
  });

  test("повторный render не плодит блоки", () => {
    const widget = mount();
    widget.render();
    widget.render();
    const heads = widget.host.innerHTML.match(/CALIBRATION/g) || [];
    expect(heads.length).toBe(1);
  });

  test("в каталоге виджет доступен в любой теме и без сервисов", () => {
    const def = Catalog.WIDGET_TYPES.calibration;
    expect(def).toBeTruthy();
    // Нет `themes` — значит не привязан к теме; нет сервисов — не гаснет
    // при отключённом Twitch или DonationAlerts.
    expect(def.themes).toBeUndefined();
    expect(def.services).toBeUndefined();
  });
});
