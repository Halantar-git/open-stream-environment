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
  Связность веб-пульта с разметкой и словарями.

  Пульт с телефона не имеет сборки и проверяется только в браузере: опечатка в
  id или ключе локали тихо оставляет пустую секцию или надпись вида
  `remote.poll`. Тест сверяет то, что ищет и подписывает remote.js.
*/

const fs = require("fs");
const path = require("path");

const read = (file) => fs.readFileSync(path.join(__dirname, "..", file), "utf8");

const html = read("remote/index.html");
const js = read("remote/remote.js");
const ru = JSON.parse(read("shared/locales/ru.json"));
const en = JSON.parse(read("shared/locales/en.json"));

const lookup = (dictionary, key) => key.split(".").reduce((node, part) => (node ? node[part] : undefined), dictionary);

describe("Web Remote", () => {
  test("все id, которые ищет скрипт, есть в разметке", () => {
    const ids = [...js.matchAll(/getElementById\("([^"]+)"\)/g)].map((match) => match[1]);
    const missing = [...new Set(ids)].filter((id) => !html.includes(`id="${id}"`));
    expect(missing).toEqual([]);
  });

  test("все подписи разметки есть в обоих словарях", () => {
    const keys = [...html.matchAll(/data-i18n(?:-placeholder|-title)?="([^"]+)"/g)].map((match) => match[1]);
    const unique = [...new Set(keys)];
    expect(unique.filter((key) => lookup(ru, key) === undefined)).toEqual([]);
    expect(unique.filter((key) => lookup(en, key) === undefined)).toEqual([]);
  });

  test("пульт умеет слот-машину, шумотеку, голосование и новые тестовые алерты", () => {
    expect(js).toContain("EVENT_TYPES.CMD_TEST_SLOT");
    expect(js).toContain("SOUNDBOARD_TRIGGER");
    expect(js).toContain("EVENT_TYPES.POLL_UPDATE");
    expect(js).toContain("EVENT_TYPES.CMD_START_POLL");
    expect(js).toContain('kind: "raid"');
    expect(js).toContain('kind: "hype_train"');
  });
});
