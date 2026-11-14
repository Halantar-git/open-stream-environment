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

  // Клеток в терминальной шкале. Как и у `terminal-goal`, считаем их по ширине
  // символа: здесь ширины панели нет, поэтому берём короткий ряд, который
  // влезает и в узкий виджет.
  const TERM_CELLS = 10;

  /// Шкала терминальной темы: `[████░░] [38%]` — как у `terminal-goal`.
  function terminalHtml(pct, showPercent) {
    const filled = Math.round((pct / 100) * TERM_CELLS);
    const on = "█".repeat(filled);
    const off = "░".repeat(TERM_CELLS - filled);
    const percent = showPercent ? `<span style="color:var(--md-on-surface-variant);"> [${Math.round(pct)}%]</span>` : "";
    return (
      `<div class="goal-bar__terminal" style="font-family:var(--font-mono);font-size:13px;line-height:1.2;white-space:nowrap;overflow:hidden;">` +
      `<span style="color:var(--md-on-surface-variant);">[</span>` +
      `<span style="color:var(--term-prompt);">${on}</span>` +
      `<span style="color:var(--md-on-surface-variant);">${off}</span>` +
      `<span style="color:var(--md-on-surface-variant);">]</span>` +
      `${percent}` +
      `</div>`
    );
  }

  /// Разметка шкалы для процента заполнения (0–100).
  function barHtml(pct, themeId, showPercent = true) {
    if (themeId === "terminal") return terminalHtml(pct, showPercent);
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
