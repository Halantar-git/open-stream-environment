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
  WLED-подсветка: вспышки идут сплошным цветом события, поэтому выбора эффектов
  прошивки для ленты и матрицы в панели нет. Свои пресеты — цвет, яркость и
  длительность — остаются и привязываются к наградам за баллы канала.
*/

const fs = require("fs");
const path = require("path");

const read = (file) => fs.readFileSync(path.join(__dirname, "..", file), "utf8");

describe("WLED", () => {
  test("выбор эффектов прошивки убран, поля матрицы и ленты на месте", () => {
    const html = read("control/control.html");
    const js = read("control/control.js");
    expect(html).not.toContain('src="../shared/wled-effects.js"');
    expect(html).not.toContain('<select id="wledEffect"></select>');
    expect(html).not.toContain('<select id="wledMatrixEffect"></select>');
    expect(js).not.toContain("renderWledEffectSelect");
    expect(html).toContain('id="wledMatrixHost"');
    expect(html).toContain('id="wledMatrixDeviceInfo"');
  });

  test("свои пресеты и команды за баллы видны в панели и словарях", () => {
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
        "wledMatrixHint",
        "wledDeviceUnknown",
        "wledDeviceStrip",
        "wledDeviceMatrix",
        "wledDeviceStripOff",
        "wledDeviceMatrixOff",
        "wledDeviceMatrixMissing",
      ].forEach((key) => {
        expect(dictionary.settings[key]).toBeTruthy();
      });
    }
  });

  test("WLED есть среди служб статуса и в карточке", () => {
    const { CONNECTION_SERVICES } = require("../shared/events");
    expect(CONNECTION_SERVICES).toContain("wled");
    expect(read("control/control.html")).toContain('id="chip-wled"');
    expect(read("control/modules/ws-client.js")).toContain('"wled"');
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
