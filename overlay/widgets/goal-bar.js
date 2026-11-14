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
  Шкала goalbar — общая для цели, Hype Train и комбо-виджета.

  Без темы Elite это обычная линейная полоса `md-linear-progress`; в Elite —
  десять сегментов фирменного отсчёта Cobra Mk II, как в отдельной цели.
  Один источник на все три виджета: иначе шкалы начинают выглядеть по-разному
  после правки любого из них.
*/
(function (root, factory) {
  const GoalBar = factory();

  if (typeof module !== "undefined" && module.exports) {
    module.exports = GoalBar;
  } else {
    root.OSEWidgets = root.OSEWidgets || {};
    root.OSEWidgets.GoalBar = GoalBar;
  }
})(typeof window !== "undefined" ? window : globalThis, function () {
  "use strict";

  const SEGMENTS = 10;

  /// Разметка шкалы для процента заполнения (0–100).
  function barHtml(pct, themeId) {
    if (themeId !== "elite") {
      return `<div class="md-linear-progress"><div class="md-linear-progress__bar" style="width:${pct}%"></div></div>`;
    }

    let cells = "";
    for (let i = 0; i < SEGMENTS; i += 1) {
      const segStart = (i * 100) / SEGMENTS;
      const segSize = 100 / SEGMENTS;
      const fill = Math.max(0, Math.min(1, (pct - segStart) / segSize));
      cells += `<div class="widget-goal__seg"><div class="widget-goal__seg-fill" style="width:${Math.round(fill * 100)}%"></div></div>`;
    }
    return `<div class="widget-goal__segments">${cells}</div>`;
  }

  return { barHtml };
});
