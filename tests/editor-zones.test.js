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
  Безопасные зоны платформ (control/modules/editor-zones.js): отступы в
  процентах холста и проверка «виджет внутри». Чистая арифметика без DOM.
*/

const { SAFE_ZONES, SAFE_ZONE_IDS, safeZoneRect, isInsideZone } = require("../control/modules/editor-zones");

describe("editor-zones: прямоугольники зон", () => {
  test("выключенная и незнакомая зона дают null", () => {
    expect(safeZoneRect("off", "16:9")).toBeNull();
    expect(safeZoneRect(undefined, "16:9")).toBeNull();
    expect(safeZoneRect("cinema", "16:9")).toBeNull();
  });

  test("Twitch отступает снизу сильнее, чем сверху", () => {
    const rect = safeZoneRect("twitch", "16:9");
    expect(rect.left).toBe(5);
    expect(rect.top).toBe(5);
    expect(rect.width).toBe(90);
    // Панель плеера и мобильный интерфейс перекрывают низ кадра.
    expect(rect.height).toBe(83);
    expect(SAFE_ZONES.twitch.bottom).toBeGreaterThan(SAFE_ZONES.twitch.top);
  });

  test("YouTube отступает снизу меньше Twitch", () => {
    const rect = safeZoneRect("youtube", "16:9");
    expect(rect.height).toBe(85);
    expect(rect.height).toBeGreaterThan(safeZoneRect("twitch", "16:9").height);
  });

  test("9:16 — центральная полоса шириной 9/16 от высоты", () => {
    const rect = safeZoneRect("vertical", "16:9");
    // 9/16 / (16/9) = 0.3164 → ~31.6% ширины по центру.
    expect(rect.width).toBeCloseTo(31.64, 1);
    expect(rect.left).toBeCloseTo(34.18, 1);
    expect(rect.top).toBe(0);
    expect(rect.height).toBe(100);
  });

  test("на вертикальном холсте полоса занимает всю ширину", () => {
    const rect = safeZoneRect("vertical", "9:16");
    expect(rect.width).toBe(100);
    expect(rect.left).toBe(0);
  });

  test("на широком холсте полоса сжимается", () => {
    const wide = safeZoneRect("vertical", "21:9");
    const normal = safeZoneRect("vertical", "16:9");
    expect(wide.width).toBeLessThan(normal.width);
  });

  test("мусор вместо пропорции считается 16:9", () => {
    expect(safeZoneRect("twitch", "не пропорция")).toEqual(safeZoneRect("twitch", "16:9"));
  });

  test("список допустимых зон совпадает с ключами таблицы", () => {
    expect(SAFE_ZONE_IDS.slice().sort()).toEqual(Object.keys(SAFE_ZONES).sort());
  });
});

describe("editor-zones: попадание виджета в зону", () => {
  const rect = safeZoneRect("twitch", "16:9"); // { left:5, top:5, w:90, h:83 }

  test("виджет внутри зоны проходит", () => {
    expect(isInsideZone({ x: 10, y: 10, w: 40, h: 20 }, rect)).toBe(true);
  });

  test("выход за любую границу ловится", () => {
    expect(isInsideZone({ x: 2, y: 10, w: 20, h: 10 }, rect)).toBe(false);
    expect(isInsideZone({ x: 50, y: 10, w: 60, h: 10 }, rect)).toBe(false);
    expect(isInsideZone({ x: 10, y: 2, w: 20, h: 10 }, rect)).toBe(false);
    expect(isInsideZone({ x: 10, y: 70, w: 20, h: 20 }, rect)).toBe(false);
  });

  test("округление при перетаскивании не даёт ложного предупреждения", () => {
    expect(isInsideZone({ x: 4.98, y: 4.98, w: 90.04, h: 83.04 }, rect)).toBe(true);
  });

  test("без зоны проверка всегда проходит", () => {
    expect(isInsideZone({ x: 0, y: 0, w: 100, h: 100 }, null)).toBe(true);
  });
});
