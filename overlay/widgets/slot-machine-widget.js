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

  Лента барабана — несколько копий набора подряд, поэтому барабан честно едет
  через обороты, а после остановки без анимации возвращается на первую копию
  выпавшего сектора: копии одинаковые, подмены не видно. Каждый барабан
  останавливается со сдвигом по времени, как на настоящей машине.

  Исход выбирается один раз в начале вращения (`pickWinners`) и не зависит от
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
  const STRIP_COPIES = 4;
  const MIN_DONATION = 100;
  const DEFAULT_SPIN_MS = 1400;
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

  class WidgetSlotMachine extends BaseWidget {
    static SECTORS = SECTORS;
    static MIN_REELS = MIN_REELS;
    static MAX_REELS = MAX_REELS;
    static sanitizeReels = sanitizeReels;
    static pickWinners = pickWinners;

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
      this._strips = [];
      this._reels = [];
      this._resultEl = null;
      this._spinning = false;
      this._reelCount = 0;
      this._resultId = null;
      this._sig = "";
    }

    settings() {
      const c = this.config || {};
      const reels = sanitizeReels(c.reels);
      return {
        reels,
        // Полный проход одного барабана: на 21 секторе короткая анимация
        // выглядит как рывок, поэтому ниже 600 мс не опускаемся.
        spinMs: Math.round(clamp(num(c.spinMs, DEFAULT_SPIN_MS), 600, 6000)),
        resultMs: Math.round(clamp(num(c.resultMs, DEFAULT_RESULT_MS), 1000, 30000)),
      };
    }

    onMount() {
      this.element.classList.add("slot");
      // Между донатами виджет не висит на экране: барабаны появляются на
      // время прокрутки и гаснут вместе с итогом, как Hype Train.
      this.element.style.opacity = "0";
      this._strips = [];
      this._reels = [];
      this._build();
      this._sig = this._settingsSig();
      const types = this.context && this.context.EVENT_TYPES;
      if (types && types.ALERT) {
        this.subscribe(types.ALERT, (alert) => {
          if (WidgetSlotMachine.shouldSpin(this.config, alert)) this.spin();
        });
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
      this._reelCount = reels.length;
      this._strips = [];
      this._reels = [];
      this._resultId = null;

      const grid = document.createElement("div");
      grid.className = "slot__reels";

      reels.forEach((labels) => {
        const reel = document.createElement("div");
        reel.className = "slot__reel";

        const strip = document.createElement("div");
        strip.className = "slot__strip";
        for (let copy = 0; copy < STRIP_COPIES; copy += 1) {
          labels.forEach((text) => {
            const sector = document.createElement("div");
            sector.className = "slot__sector";
            sector.textContent = text || "—";
            strip.appendChild(sector);
          });
        }
        reel.appendChild(strip);
        grid.appendChild(reel);

        this._reels.push(reel);
        this._strips.push(strip);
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

    spin() {
      if (this._spinning) return false;
      const { reels, spinMs, resultMs } = this.settings();
      if (!this._strips.length) return false;

      this._spinning = true;
      this.element.style.opacity = "1";
      if (this._resultId != null) {
        this.clearTimer(this._resultId);
        this._resultId = null;
      }
      this._resultEl.classList.remove("is-visible");
      this._resultEl.textContent = "";
      this._reels.forEach((reel) => reel.classList.remove("is-won"));

      const winners = pickWinners(reels.length);
      const gap = Math.max(150, Math.round(spinMs * 0.45));
      // Каждый барабан делает полный оборот по копиям ленты и тормозит на
      // выпавшем секторе последней копии.
      const sectorShift = 100 / (STRIP_COPIES * SECTORS);
      const lastCopy = (STRIP_COPIES - 1) * SECTORS;
      let settled = 0;

      winners.forEach((target, index) => {
        this.later(() => {
          const strip = this._strips[index];
          const reel = this._reels[index];
          if (!strip) return;
          if (reel) reel.classList.add("is-spinning");
          // translate3d — слой на GPU: на скриншейре лента идёт плавно, без
          // дёрганья; лёгкий перелёт в кривой даёт «доводку» барабана.
          strip.style.transition = `transform ${spinMs}ms cubic-bezier(0.16, 0.9, 0.24, 1.06)`;
          strip.style.transform = `translate3d(0, -${(lastCopy + target) * sectorShift}%, 0)`;

          this.later(() => {
            // Возврат на первую копию: те же сектора, поэтому переход снимается.
            strip.style.transition = "none";
            strip.style.transform = `translate3d(0, -${target * sectorShift}%, 0)`;
            if (reel) {
              reel.classList.remove("is-spinning");
              reel.classList.add("is-won");
            }
            settled += 1;
            if (settled === winners.length) this._finish(reels, winners, resultMs);
          }, spinMs + 40);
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
      this._resultId = this.later(() => {
        this._resultId = null;
        this._resultEl.classList.remove("is-visible");
        this._reels.forEach((reel) => reel.classList.remove("is-won"));
        this.element.style.opacity = "0";
      }, resultMs);
    }
  }

  return WidgetSlotMachine;
});
