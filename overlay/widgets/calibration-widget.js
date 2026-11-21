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
  Калибровочная карточка — служебный виджет для проверки цепочки захвата OBS.

  Здесь важно не «красиво», а точно: шахматка прозрачности показывает грязные
  края альфы, ступенчатая шкала — полосы после кодирования, пара «чёрный /
  около-чёрный» и «белый / около-белый» — совпадает ли полный и ограниченный
  диапазон, а чистые R/G/B/Y — насколько цветность съедает 4:2:0. Поэтому цвета
  жёстко заданы и никогда не берутся из токенов темы: измерять ими нечего.

  В эфире карточка не нужна — её ставят на сцену один раз, проверяют захват и
  убирают.
*/
(function (root, factory) {
  const BaseWidget =
    typeof module !== "undefined" && module.exports
      ? require("./base-widget")
      : root.OSEWidgets && root.OSEWidgets.BaseWidget;
  const WidgetCalibration = factory(BaseWidget);

  if (typeof module !== "undefined" && module.exports) {
    module.exports = WidgetCalibration;
  } else {
    root.OSEWidgets = root.OSEWidgets || {};
    root.OSEWidgets.WidgetCalibration = WidgetCalibration;
  }
})(typeof window !== "undefined" ? window : globalThis, function (BaseWidget) {
  "use strict";

  // Восемь ступеней: больше на узкой плашке сливаются в гладкий градиент и
  // перестают показывать, где именно начинается полоса.
  const RAMP_STEPS = 8;

  // Чистые каналы: 4:2:0 размывает границы именно насыщенных цветов.
  const CHROMA = ["#ff0000", "#00ff00", "#0000ff", "#ffff00"];

  // 0 и 255 — полный диапазон, 16 и 235 — ограниченный. Если первые два
  // слились в один, а вторые тоже — тракт режет уровни.
  const LEVELS = ["#000000", "#101010", "#ebebeb", "#ffffff"];
  // Подписи к плашкам уровней — в том же порядке, что и цвета.
  const LEVEL_LABELS = ["0", "16", "235", "255"];

  function graySteps() {
    const cells = [];
    for (let i = 0; i < RAMP_STEPS; i += 1) {
      const value = Math.round((i / (RAMP_STEPS - 1)) * 255);
      const hex = value.toString(16).padStart(2, "0");
      cells.push(`<i style="background:#${hex}${hex}${hex}"></i>`);
    }
    return cells.join("");
  }

  class WidgetCalibration extends BaseWidget {
    constructor(config, context) {
      super(config, context);
      this.host = null;
    }

    onMount() {
      this.host = document.createElement("div");
      this.host.className = "widget-calib";
      this.element.appendChild(this.host);
      this.render();
    }

    onUnmount() {
      if (this.host) this.host.innerHTML = "";
      this.host = null;
    }

    render() {
      if (!this.host) return;
      this.host.innerHTML = this._html();
    }

    _html() {
      const chroma = CHROMA.map((color) => `<i style="background:${color}"></i>`).join("");
      // Номер стоит под своей плашкой: подпись строкой шире ячейки и
      // уезжает в соседний блок на узком виджете.
      const levels =
        LEVELS.map((color) => `<i style="background:${color}"></i>`).join("") +
        LEVELS.map((_, index) => `<span>${LEVEL_LABELS[index]}</span>`).join("");
      return `<div class="widget-calib__head">CALIBRATION</div>
        <div class="widget-calib__grid">
          <div class="widget-calib__cell">
            <div class="widget-calib__checker"></div>
            <span class="widget-calib__cap">ALPHA</span>
          </div>
          <div class="widget-calib__cell">
            <div class="widget-calib__chroma">${chroma}</div>
            <span class="widget-calib__cap">CHROMA</span>
          </div>
          <div class="widget-calib__cell">
            <div class="widget-calib__levels">${levels}</div>
            <span class="widget-calib__cap">LEVELS</span>
          </div>
          <div class="widget-calib__cell">
            <div class="widget-calib__luma">
              <div class="widget-calib__ramp"></div>
              <div class="widget-calib__steps">${graySteps()}</div>
            </div>
            <span class="widget-calib__cap">LUMA</span>
          </div>
        </div>`;
    }
  }

  return WidgetCalibration;
});
