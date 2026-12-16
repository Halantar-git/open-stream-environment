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
  Слот-машина.

  2–5 барабанов, на каждом 5 секторов с подписями пользователя. Крутится от
  разового доната не ниже порога (`minDonation`), а не от накопленной суммы.

  Барабан — пятиугольная призма в 3D: пять граней повёрнуты на 72° и отодвинуты
  на радиус вписанной окружности (`radius = (cell / 2) / tan(π / 5)`), а сама
  призма вращается через `rotateX`. В окне видно 2,4 сектора — центральный и
  края соседних, — поэтому прокрутка читается как механика, а не как список.

  Между донатами виджет скрыт и появляется только на время прокрутки. Исход
  выбирается один раз в начале вращения (`pickWinners`) и не зависит от
  анимации: если вкладка перерисуется посреди прокрутки, выпадут те же сектора.
*/
(function (root, factory) {
  const BaseWidget =
    typeof module !== "undefined" && module.exports
      ? require("./base-widget")
      : root.OSEWidgets && root.OSEWidgets.BaseWidget;
  const WidgetSlotMachine = factory(BaseWidget);

  if (typeof module !== "undefined" && module.exports) {
    module.exports = WidgetSlotMachine;
  } else {
    root.OSEWidgets = root.OSEWidgets || {};
    root.OSEWidgets.WidgetSlotMachine = WidgetSlotMachine;
  }
})(typeof window !== "undefined" ? window : globalThis, function (BaseWidget) {
  "use strict";

  const SECTORS = 5;
  const MIN_REELS = 2;
  const MAX_REELS = 5;
  // Угол между гранями призмы: 360 / 5 = 72°.
  const ANGLE_STEP = 360 / SECTORS;
  // Радиус вписанной окружности пятиугольника: (h / 2) / tan(π / 5) ≈ 0,6882 h.
  // Та же величина продублирована в CSS как `--slot-radius`.
  const RADIUS_FACTOR = 0.6882;
  const EXTRA_SPINS = 5;
  const MIN_DONATION = 100;
  const DEFAULT_SPIN_MS = 2400;
  const DEFAULT_RESULT_MS = 5000;
  const LABEL_LIMIT = 24;

  const clamp = (value, lo, hi) => Math.min(hi, Math.max(lo, value));
  const num = (value, fallback) => (Number.isFinite(Number(value)) ? Number(value) : fallback);
  const cleanLabel = (value) => String(value == null ? "" : value).trim().slice(0, LABEL_LIMIT);

  /*
    Конфиг приходит из панели и из JSON-файла — формат может быть каким угодно
    (старая версия, ручная правка). Приводим к 2–5 барабанам по 5 подписей,
    чтобы виджет никогда не остался без сетки.
  */
  function sanitizeReels(input) {
    const source = Array.isArray(input) ? input : [];
    const reels = source.slice(0, MAX_REELS).map((reel) => {
      const list = Array.isArray(reel) ? reel.slice(0, SECTORS).map(cleanLabel) : [];
      while (list.length < SECTORS) list.push("");
      return list;
    });
    while (reels.length < MIN_REELS) reels.push(["", "", "", "", ""]);
    return reels;
  }

  function pickWinners(count, random = Math.random) {
    const winners = [];
    for (let i = 0; i < count; i += 1) {
      const roll = Math.floor(Number(random()) * SECTORS);
      winners.push(Math.min(SECTORS - 1, Math.max(0, roll)));
    }
    return winners;
  }

  // Исход из серверного броска (`slotRoll` в алерте): все Browser Sources
  // должны показать одну комбинацию. Некорректный или короткий массив — как
  // отсутствие: тогда кидаем сами (старый сервер без поля).
  function winnersFromRoll(roll, count) {
    if (!Array.isArray(roll) || roll.length < count) return pickWinners(count);
    return roll.slice(0, count).map((value) => {
      const sector = Math.round(Number(value));
      return Number.isFinite(sector) ? Math.min(SECTORS - 1, Math.max(0, sector)) : 0;
    });
  }

  function drumTransform(angle) {
    return `translateZ(calc(var(--slot-radius) * -1)) rotateX(${angle}deg)`;
  }

  function faceTransform(index) {
    return `rotateX(${index * ANGLE_STEP}deg) translateZ(var(--slot-radius))`;
  }

  class WidgetSlotMachine extends BaseWidget {
    static SECTORS = SECTORS;
    static MIN_REELS = MIN_REELS;
    static MAX_REELS = MAX_REELS;
    static ANGLE_STEP = ANGLE_STEP;
    static RADIUS_FACTOR = RADIUS_FACTOR;
    static sanitizeReels = sanitizeReels;
    static pickWinners = pickWinners;
    static winnersFromRoll = winnersFromRoll;

    static threshold(config) {
      return Math.max(0, num(config && config.minDonation, MIN_DONATION));
    }

    // Разовый донат: чистое «сумма >= порог», без накопления за стрим.
    static shouldSpin(config, alert) {
      if (!alert || alert.kind !== "donation") return false;
      const amount = Number(alert.amount);
      if (!Number.isFinite(amount)) return false;
      return amount >= WidgetSlotMachine.threshold(config);
    }

    constructor(config, context) {
      super(config, context);
      this._drums = [];
      this._reels = [];
      this._angles = [];
      this._resultEl = null;
      this._spinning = false;
      this._resultId = null;
      this._sig = "";
    }

    settings() {
      const c = this.config || {};
      const reels = sanitizeReels(c.reels);
      return {
        reels,
        // 3D-барабан с пятью оборотами на 600 мс выглядит рывком, поэтому
        // нижняя граница выше, чем у плоской ленты.
        spinMs: Math.round(clamp(num(c.spinMs, DEFAULT_SPIN_MS), 800, 6000)),
        resultMs: Math.round(clamp(num(c.resultMs, DEFAULT_RESULT_MS), 1000, 30000)),
      };
    }

    onMount() {
      this.element.classList.add("slot");
      // Между донатами виджет не висит на экране: барабаны появляются на
      // время прокрутки и гаснут вместе с итогом, как Hype Train.
      this.element.style.opacity = "0";
      this._build();
      this._sig = this._settingsSig();
      const types = this.context && this.context.EVENT_TYPES;
      if (types && types.ALERT) {
        this.subscribe(types.ALERT, (alert) => {
          if (WidgetSlotMachine.shouldSpin(this.config, alert)) this.spin(alert && alert.slotRoll);
        });
      }
      // Кнопка «Прокрутить» в панели «Отладка» крутит машину в обход порога.
      if (types && types.CMD_TEST_SLOT) {
        this.subscribe(types.CMD_TEST_SLOT, (payload) => this.spin(payload && payload.slotRoll));
      }
    }

    _settingsSig() {
      const s = this.settings();
      return JSON.stringify([s.reels, s.spinMs, s.resultMs]);
    }

    onUpdate() {
      // `update` зовётся на каждом syncLayout, а не только при правке — поэтому
      // пересобираем и сбрасываем прокрутку только когда настройки изменились.
      const sig = this._settingsSig();
      if (sig === this._sig) return;
      this._sig = sig;
      this._cancelSpin();
      this._build();
    }

    onUnmount() {
      this._spinning = false;
    }

    // ---- DOM ----

    _build() {
      this.element.textContent = "";
      const { reels } = this.settings();
      this._drums = [];
      this._reels = [];
      this._angles = [];
      this._resultId = null;

      const grid = document.createElement("div");
      grid.className = "slot__reels";

      reels.forEach((labels) => {
        const reel = document.createElement("div");
        reel.className = "slot__reel";

        const drum = document.createElement("div");
        drum.className = "slot__drum";
        drum.style.transform = drumTransform(0);

        labels.forEach((text, index) => {
          const sector = document.createElement("div");
          sector.className = "slot__sector";
          sector.textContent = text || "—";
          sector.style.transform = faceTransform(index);
          drum.appendChild(sector);
        });

        reel.appendChild(drum);
        grid.appendChild(reel);

        this._reels.push(reel);
        this._drums.push(drum);
        this._angles.push(0);
      });

      this.element.appendChild(grid);

      const result = document.createElement("div");
      result.className = "slot__result";
      this.element.appendChild(result);
      this._resultEl = result;
    }

    // ---- spin ----

    _cancelSpin() {
      if (this._resultId != null) {
        this.clearTimer(this._resultId);
        this._resultId = null;
      }
      this._spinning = false;
      this._reels.forEach((reel) => reel.classList.remove("is-spinning", "is-won"));
      this.element.style.opacity = "0";
    }

    spin(roll) {
      if (this._spinning) return false;
      const { reels, spinMs, resultMs } = this.settings();
      if (!this._drums.length) return false;

      this._spinning = true;
      this.element.style.opacity = "1";
      if (this._resultId != null) {
        this.clearTimer(this._resultId);
        this._resultId = null;
      }
      this._resultEl.classList.remove("is-visible");
      this._resultEl.textContent = "";
      this._reels.forEach((reel) => reel.classList.remove("is-won"));

      const winners = winnersFromRoll(roll, reels.length);
      const gap = Math.max(150, Math.round(spinMs * 0.45));
      let settled = 0;

      winners.forEach((target, index) => {
        this.later(() => {
          const drum = this._drums[index];
          const reel = this._reels[index];
          if (!drum) return;
          if (reel) reel.classList.add("is-spinning");

          // Барабан всегда едет в одну сторону (отрицательный угол по X), чтобы
          // не крутиться назад. Конечный угол — тот, при котором нужная грань
          // смотрит на зрителя: −target · 72°.
          const start = this._angles[index] || 0;
          const base = -target * ANGLE_STEP;
          let delta = base - (start % 360);
          if (delta > 0) delta -= 360;
          const end = start + delta - EXTRA_SPINS * 360;
          this._angles[index] = end;

          drum.style.transition = `transform ${spinMs}ms cubic-bezier(0.2, 0.85, 0.25, 1.08)`;
          drum.style.transform = drumTransform(end);

          this.later(() => {
            // Доводим угол до точного −target·72° без накопленных оборотов,
            // чтобы следующий спин считался от честной позиции.
            const settledAngle = ((base % 360) + 360) % 360;
            drum.style.transition = "none";
            drum.style.transform = drumTransform(settledAngle);
            this._angles[index] = settledAngle;
            if (reel) {
              reel.classList.remove("is-spinning");
              reel.classList.add("is-won");
            }
            settled += 1;
            if (settled === winners.length) this._finish(reels, winners, resultMs);
          }, spinMs + 60);
        }, index * gap);
      });

      return true;
    }

    _finish(reels, winners, resultMs) {
      this._spinning = false;
      const phrase = winners
        .map((sector, index) => reels[index][sector])
        .filter((text) => text !== "")
        .join(" · ");
      this._resultEl.textContent = phrase || "—";
      this._resultEl.classList.add("is-visible");
      this._emitAlert(phrase, resultMs);
      this._resultId = this.later(() => {
        this._resultId = null;
        this._resultEl.classList.remove("is-visible");
        this._reels.forEach((reel) => reel.classList.remove("is-won"));
        this.element.style.opacity = "0";
      }, resultMs);
    }

    // Выпавшая фраза уходит алертом через шину оверлея: карточку покажет
    // алертный виджет текущей темы, а тикер добавит строку. Чужие события
    // на ту же шину приходят как есть, цикл не возникает: shouldSpin
    // реагирует только на donation.
    _emitAlert(phrase, resultMs) {
      const bus = this.context && this.context.bus;
      const types = this.context && this.context.EVENT_TYPES;
      if (!phrase || !bus || !types || !types.ALERT) return;
      bus.emit(types.ALERT, {
        kind: "slot_result",
        user: phrase,
        phrase,
        durationMs: resultMs,
      });
    }
  }

  return WidgetSlotMachine;
});
