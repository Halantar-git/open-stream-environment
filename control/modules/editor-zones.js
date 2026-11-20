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
  Безопасные зоны платформ для редактора раскладки.

  Это не телевизионный титл-сейф: зритель смотрит стрим в плеере, а не на
  телевизоре с оверсканом. Прячется другое — нижняя панель управления плеера
  (появляется при наведении и перекрывает низ кадра) и интерфейс мобильных
  клиентов, где низ и края заняты чатом и кнопками. Поэтому внизу запас больше,
  чем сверху, — ровно наоборот тому, как выглядит вещательная рамка.

  Числа — проценты холста, а не пиксели: раскладка живёт в процентах, и зона
  должна совпадать с ней на любом соотношении сторон.

  «9:16» не рамка, а центральная полоса: вертикальная нарезка для Shorts и
  TikTok обрезает бока, и всё, что снаружи полосы, в клип не попадёт.

  Скрипт грузится до `control.js` (как `guards.js`) и отдаёт всё в
  `window.ControlZones`; в тестах — через `module.exports`.
*/
(function (root, factory) {
  const api = factory();

  if (typeof module !== "undefined" && module.exports) {
    module.exports = api;
  } else {
    root.ControlZones = api;
  }
})(typeof window !== "undefined" ? window : globalThis, function () {
  "use strict";

  /** Отступы зоны в процентах холста: `{ top, right, bottom, left }`. */
  const SAFE_ZONES = {
    off: null,
    // Twitch, десктоп и мобильный клиент: панель плеера снизу плюс запас под
    // пальцы, края по 5%, чтобы никто не прилипал к границе кадра.
    twitch: { top: 5, right: 5, bottom: 12, left: 5 },
    // YouTube: своя панель ниже и тоньше, но прогресс-бар и кнопки так же
    // перекрывают кадр при наведении.
    youtube: { top: 5, right: 5, bottom: 10, left: 5 },
    // Полоса 9:16 по центру — то, что выживет при перезаливе в вертикаль.
    vertical: { vertical: true },
  };

  const SAFE_ZONE_IDS = ["off", "twitch", "youtube", "vertical"];

  const DEFAULT_RATIO = 16 / 9;

  function parseRatio(value) {
    const match = String(value || "16:9").match(/^(\d+(?:\.\d+)?):(\d+(?:\.\d+)?)$/);
    if (!match) return DEFAULT_RATIO;
    const width = parseFloat(match[1]);
    const height = parseFloat(match[2]);
    if (!(width > 0) || !(height > 0)) return DEFAULT_RATIO;
    return width / height;
  }

  /**
   * Прямоугольник зоны в процентах холста: `{ left, top, width, height }`.
   * `null` — зона выключена (или значение незнакомое).
   */
  function safeZoneRect(id, aspectRatio) {
    const zone = SAFE_ZONES[id];
    if (!zone) return null;

    if (zone.vertical) {
      // Вертикальная полоса в кадре шириной `ratio`: при 16:9 это ~31.6%
      // ширины. На уже вертикальном холсте полоса совпадает с кадром целиком.
      const canvasRatio = parseRatio(aspectRatio);
      const band = Math.min(100, (9 / 16 / canvasRatio) * 100);
      return { left: (100 - band) / 2, top: 0, width: band, height: 100 };
    }

    return {
      left: zone.left,
      top: zone.top,
      width: 100 - zone.left - zone.right,
      height: 100 - zone.top - zone.bottom,
    };
  }

  /**
   * Виджет целиком внутри зоны? Допуск в сотые доли процента — чтобы округление
   * при перетаскивании не давало ложных предупреждений.
   */
  function isInsideZone(inst, rect) {
    if (!rect || !inst) return true;
    const epsilon = 0.05;
    return (
      inst.x >= rect.left - epsilon &&
      inst.y >= rect.top - epsilon &&
      inst.x + inst.w <= rect.left + rect.width + epsilon &&
      inst.y + inst.h <= rect.top + rect.height + epsilon
    );
  }

  return { SAFE_ZONES, SAFE_ZONE_IDS, safeZoneRect, isInsideZone };
});
