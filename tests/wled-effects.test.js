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
  Встроенный список эффектов WLED.

  Панель выбирает эффект по номеру `fx`, а это число уходит в прошивку. Опечатка
  в номере или дубль тихо включали бы не тот эффект, а список без Solid ломал
  бы выбор по умолчанию — поэтому проверяем сам словарь и его подключение.
*/

const fs = require("fs");
const path = require("path");

const { WLED_EFFECTS, WLED_2D_EFFECTS } = require("../shared/wled-effects");

const read = (file) => fs.readFileSync(path.join(__dirname, "..", file), "utf8");

describe("WLED effects", () => {
  test("список полный, номера уникальны и идут по возрастанию", () => {
    expect(WLED_EFFECTS.length).toBeGreaterThan(200);
    expect(WLED_EFFECTS[0]).toEqual([0, "Solid"]);
    WLED_EFFECTS.forEach(([id, name], index) => {
      expect(Number.isInteger(id)).toBe(true);
      expect(typeof name).toBe("string");
      expect(name.length).toBeGreaterThan(0);
      if (index > 0) expect(id).toBeGreaterThan(WLED_EFFECTS[index - 1][0]);
    });
  });

  test("панель подключает список и рисует выбор эффекта", () => {
    const html = read("control/control.html");
    const js = read("control/control.js");
    expect(html).toContain('src="../shared/wled-effects.js"');
    expect(html).toContain('<select id="wledEffect"></select>');
    expect(html).toContain('<select id="wledMatrixEffect"></select>');
    expect(html).toContain('id="wledMatrixHost"');
    expect(html).toContain('id="wledMatrixDeviceInfo"');
    expect(js).toContain("SharedWledEffects");
    expect(js).toContain("renderWledEffectSelect");
  });

  test("подпись эффекта вне списка есть в обоих словарях", () => {
    for (const file of ["shared/locales/ru.json", "shared/locales/en.json"]) {
      const dictionary = JSON.parse(read(file));
      expect(dictionary.settings.wledEffectCustom).toContain("{{id}}");
    }
  });

  test("свои эффекты и команды за баллы видны в панели и словарях", () => {
    const html = read("control/control.html");
    const js = read("control/control.js");
    expect(html).toContain('id="wledEffectsList"');
    expect(html).toContain('id="wledCommandsList"');
    expect(js).toContain("renderWledEffects");
    expect(js).toContain("renderWledCommands");
    for (const file of ["shared/locales/ru.json", "shared/locales/en.json"]) {
      const dictionary = JSON.parse(read(file));
      ["wledEffects", "wledCommands", "wledCommandNoEffect", "wledErrorEffect"].forEach((key) => {
        expect(dictionary.settings[key]).toBeTruthy();
      });
      expect(dictionary.help.wled.p5).toBeTruthy();
      expect(dictionary.help.wled.p6).toBeTruthy();
      [
        "wledMatrix",
        "wledMatrixHost",
        "wledMatrixHostHint",
        "wledMatrixEffect",
        "wledMatrixHint",
        "wledStripEffect",
        "wledSpeed",
        "wledIntensity",
        "wledDeviceUnknown",
        "wledDeviceStrip",
        "wledDeviceMatrix",
        "wledDeviceStripOff",
        "wledDeviceMatrixOff",
        "wledDeviceMatrixMissing",
      ].forEach((key) => {
          expect(dictionary.settings[key]).toBeTruthy();
        }
      );
    }
  });

  test("WLED есть среди служб статуса и в карточке", () => {
    const { CONNECTION_SERVICES } = require("../shared/events");
    expect(CONNECTION_SERVICES).toContain("wled");
    expect(read("control/control.html")).toContain('id="chip-wled"');
    expect(read("control/modules/ws-client.js")).toContain('"wled"');
  });

  test("2D-эффекты помечены и есть в общем списке", () => {
    expect(WLED_2D_EFFECTS.length).toBeGreaterThan(20);
    const ids = new Set(WLED_EFFECTS.map(([id]) => id));
    WLED_2D_EFFECTS.forEach((id) => expect(ids.has(id)).toBe(true));
    expect(WLED_2D_EFFECTS).toContain(126);
    expect(WLED_2D_EFFECTS).not.toContain(0);
  });

  test("в отладке есть варианты теста подсветки по событиям", () => {
    const debug = read("control/modules/debug-panel.js");
    expect(debug).toContain("WLED_TESTS");
    ["wled_donation", "wled_follow", "wled_sub", "wled_raid", "wled_hype_train", "wled_reward"].forEach((test) => {
      expect(debug).toContain(test);
    });
    for (const file of ["shared/locales/ru.json", "shared/locales/en.json"]) {
      const dictionary = JSON.parse(read(file));
      [
        "testWled",
        "wledDonation",
        "wledFollow",
        "wledSub",
        "wledGift",
        "wledCheer",
        "wledRaid",
        "wledHypeTrain",
        "wledReward",
        "wledWheel",
        "wledSlot",
      ].forEach((key) => {
        expect(dictionary.debug[key]).toBeTruthy();
      });
    }
  });
});
