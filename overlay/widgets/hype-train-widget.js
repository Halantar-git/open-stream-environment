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
  Hype Train widget — уровень поезда, шкала до следующего уровня и таймер.

  Данные приходят готовым состоянием (`hype_train`): сервер хранит текущий
  поезд и отдаёт его в снимке, поэтому перезагруженный в OBS источник видит
  поезд сразу. Пока поезда нет, виджет скрыт — как окно алерта до события.

  Корпус переиспользует панель цели (`widget-goal`) вместе с её оформлением
  во всех темах: подписи и шкала остаются своими, а рамка, фон и вырезы —
  общими, чтобы виджет выглядел частью набора.
*/
(function (root, factory) {
  const BaseWidget =
    typeof module !== "undefined" && module.exports
      ? require("./base-widget")
      : root.OSEWidgets && root.OSEWidgets.BaseWidget;
  const HypeTrainWidget = factory(BaseWidget);

  if (typeof module !== "undefined" && module.exports) {
    module.exports = HypeTrainWidget;
  } else {
    root.OSEWidgets = root.OSEWidgets || {};
    root.OSEWidgets.HypeTrainWidget = HypeTrainWidget;
  }
})(typeof window !== "undefined" ? window : globalThis, function (BaseWidget) {
  "use strict";

  // Доля до следующего уровня. `goal` — порог текущего уровня, `progress` —
  // сколько набрано внутри него; оба приходят от Twitch.
  function percentOf(train) {
    const goal = Number(train && train.goal) || 0;
    const progress = Number(train && train.progress) || 0;
    if (goal <= 0) return 0;
    return Math.max(0, Math.min(100, Math.round((progress / goal) * 100)));
  }

  // Остаток до сброса поезда: `expires_at` — ISO-время от Twitch.
  function timeLeft(expiresAt) {
    const at = Date.parse(String(expiresAt || ""));
    if (!Number.isFinite(at)) return "";
    const seconds = Math.max(0, Math.floor((at - Date.now()) / 1000));
    const minutes = Math.floor(seconds / 60);
    return `${minutes}:${String(seconds % 60).padStart(2, "0")}`;
  }

  class HypeTrainWidget extends BaseWidget {
    onMount() {
      this.host = document.createElement("div");
      // Корпус цели: фон, рамка, радиус и вырез темы — из общего набора.
      this.host.className = "widget-goal widget-hype";
      this.element.appendChild(this.host);

      this._applyPerspective();

      this.timeEl = null;

      const { EVENT_TYPES } = this.context;
      this.subscribe(EVENT_TYPES.HYPE_TRAIN_UPDATE, () => this.render());
      this.subscribe(EVENT_TYPES.LOCALES, () => this.render());
      // Таймер идёт сам: в тихом поезде событий нет, а минуты должны таять.
      this.every(() => this._tickTimer(), 1000);
    }

    onUnmount() {
      this.host = null;
      this.timeEl = null;
    }

    onUpdate(prev, next) {
      if (prev.perspective !== next.perspective || prev.perspectiveDirection !== next.perspectiveDirection) {
        this._applyPerspective();
      }
    }

    // Наклон (0–100) и его направление из инспектора — тот же приём, что у
    // целей и лент: наклоняется сам элемент, содержимое остаётся в своих
    // координатах, поэтому текст не растягивается вместе с перспективой.
    _applyPerspective() {
      const value = Math.max(0, Math.min(100, Number(this.config.perspective) || 0));
      if (!value) {
        this._setTilt("");
        return;
      }
      const magnitude = value * 0.15; // 0 .. 15deg
      const direction = this.config.perspectiveDirection || "left";
      let ry = -magnitude;
      let rx = magnitude * 0.2;
      if (direction === "right") {
        ry = magnitude;
      } else if (direction === "up") {
        ry = 0;
        rx = magnitude;
      } else if (direction === "down") {
        ry = 0;
        rx = -magnitude;
      }
      this._setTilt(`perspective(1200px) rotateY(${ry}deg) rotateX(${rx}deg)`);
    }

    render() {
      if (!this.host) return;
      const { t, state, escapeHtml, formatMoney } = this.context;
      const train = state.hypeTrain;
      const active = Boolean(train && train.active);

      // Как окно алерта: до события виджет не занимает место на экране.
      this.element.style.opacity = active ? "1" : "0";
      if (!active) {
        this.host.innerHTML = "";
        this.timeEl = null;
        return;
      }

      const level = Number(train.level) || 1;
      const pct = percentOf(train);
      const title = this.config.title || t("hypeTrain.title");
      const total = formatMoney(Number(train.total) || 0);
      const goal = formatMoney(Number(train.goal) || 0);
      const time = timeLeft(train.expiresAt);

      const top = this.config.showTop === false ? null : this._topContribution(train);
      const topHtml = top
        ? `<div class="widget-hype__top">${escapeHtml(
            t("hypeTrain.top", { user: top.user, value: formatMoney(top.value) }),
          )}</div>`
        : "";

      this.host.classList.toggle("widget-goal--no-bg", this.config.showBackground === false);
      this.host.innerHTML = `
        <div class="widget-goal__row">
          <span class="widget-goal__title">${escapeHtml(title)}</span>
          <span class="widget-goal__amounts"><b>${escapeHtml(t("hypeTrain.level", { level }))}</b></span>
        </div>
        ${this._barHtml(pct)}
        <div class="widget-goal__row widget-hype__meta">
          <span class="widget-goal__amounts">${escapeHtml(t("hypeTrain.progress", { current: total, target: goal }))}</span>
          <span class="widget-hype__timer" data-role="timer">${this.config.showTimer === false ? "" : escapeHtml(time)}</span>
        </div>
        ${topHtml}`;

      this.timeEl = this.host.querySelector('[data-role="timer"]');
    }

    _barHtml(pct) {
      // Та же шкала, что у goalbar: в теме Elite — сегментный отсчёт Cobra,
      // в остальных — обычная линейная полоса.
      if (this.context.activeThemeId !== "elite") {
        return `<div class="md-linear-progress"><div class="md-linear-progress__bar" style="width:${pct}%"></div></div>`;
      }

      const SEGMENTS = 10;
      let cells = "";
      for (let i = 0; i < SEGMENTS; i += 1) {
        const segStart = (i * 100) / SEGMENTS;
        const segSize = 100 / SEGMENTS;
        const fill = Math.max(0, Math.min(1, (pct - segStart) / segSize));
        cells += `<div class="widget-goal__seg"><div class="widget-goal__seg-fill" style="width:${Math.round(fill * 100)}%"></div></div>`;
      }
      return `<div class="widget-goal__segments">${cells}</div>`;
    }

    // Первый вклад по сумме: Twitch уже сортирует список, но берём по значению,
    // чтобы порядок не зависел от версии события.
    _topContribution(train) {
      const list = Array.isArray(train && train.topContributions) ? train.topContributions : [];
      let best = null;
      for (const item of list) {
        const value = Number(item && item.value) || 0;
        if (!best || value > best.value) {
          best = { user: String((item && item.user_name) || ""), value };
        }
      }
      return best && best.user ? best : null;
    }

    // Таймер обновляется точечно: перерисовка панели на каждой секунде мигала
    // бы шкалой и сбивала анимацию заполнения.
    _tickTimer() {
      if (!this.timeEl || this.config.showTimer === false) return;
      const train = this.context.state.hypeTrain;
      if (!train || !train.active) return;
      this.timeEl.textContent = timeLeft(train.expiresAt);
    }
  }

  return HypeTrainWidget;
});
