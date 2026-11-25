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
  Проверка самих файлов CI.

  Ошибка в workflow не видна ни линту, ни локальным тестам: она проявляется
  ровно тогда, когда что-то пошло не так — при первом запуске на другой ОС или
  при попытке выпустить релиз. Здесь читаются те же файлы и проверяется то, что
  ломается тише всего:

    * matrix прогоняет линт и тесты на всех трёх платформах, на которых
      поставляется приложение;
    * версия Node в CI совпадает с engines.node — иначе CI проверяет не ту среду,
      в которой приложение запускается;
    * каждый «npm run <скрипт>» из workflow существует в package.json: опечатка
      вроде `distt:win` иначе всплыла бы только в день релиза;
    * бэкенд на Rust — под тем же гейтом: `cargo test`/`cargo clippy` в CI и в
      релизе, иначе порт на Tauri мог бы уехать в релиз красным;
    * релизный workflow запускается по тегу, отказывается собирать версию, не
      совпадающую с package.json/tauri.conf.json, и подписывает обновления;
    * релиз собирает ровно один workflow: два сборщика на один тег — это гонка
      за один и тот же черновик, а не двойная страховка;
    * Rust-кэш сохраняется только с main: квота Actions-хранилища на Free-плане —
      полгигабайта, а `target/` на трёх ОС весит сотни мегабайт;
    * десктопные установщики складываются в единственный черновик релиза
      (`tauri-action` по `tagName`), а не размножаются по платформам. Так было
      сломано на Electron-версии (v3.2.5): публиковал каждый job матрицы, и по
      тегу выходило три релиза с неполным набором файлов;
    * уведомление сайта после публикации релиза шлёт то событие и тому
      репозиторию, которые сайт слушает: опечатка здесь ничего не ломает — сайт
      просто никогда не пересоберётся, и видно это будет только по устаревшей
      версии на странице.
*/

const fs = require("fs");
const path = require("path");

const pkg = require("../package.json");

const WORKFLOWS_DIR = path.join(__dirname, "..", ".github", "workflows");

function workflow(name) {
  return fs.readFileSync(path.join(WORKFLOWS_DIR, name), "utf8");
}

const ci = workflow("ci.yml");
const release = workflow("release.yml");
const updaterFeed = workflow("updater-feed.yml");
const notify = workflow("notify-site.yml");

// Все «npm run <скрипт>» и «script: <скрипт>» из workflow (matrix передаёт имя
// скрипта именно так).
function referencedScripts(source) {
  const out = new Set();
  const runRe = /npm run ([A-Za-z0-9:_-]+)/g;
  const matrixRe = /^\s*script:\s*([A-Za-z0-9:_-]+)\s*$/gm;
  let match;
  while ((match = runRe.exec(source))) out.add(match[1]);
  while ((match = matrixRe.exec(source))) out.add(match[1]);
  return [...out];
}

describe("CI: файлы workflow", () => {
  test("тесты и линт гоняются на всех платформах поставки", () => {
    ["ubuntu-latest", "windows-latest", "macos-latest"].forEach((os) => {
      expect({ os, present: ci.includes(os) }).toEqual({ os, present: true });
    });
    expect(ci).toContain("runs-on: ${{ matrix.os }}");
    expect(ci).toContain("fail-fast: false");
  });

  test("в CI те же шаги, что и локально: install → lint → test", () => {
    expect(ci).toContain("npm ci");
    expect(ci).toContain("npm run lint");
    expect(ci).toContain("npm test");
    expect(ci.indexOf("npm ci")).toBeLessThan(ci.indexOf("npm run lint"));
    expect(ci.indexOf("npm run lint")).toBeLessThan(ci.indexOf("npm test"));
  });

  test("Rust-бэкенд под тем же гейтом, что и фронт", () => {
    // Порт на Tauri нельзя выпустить, не прогнав его тесты и clippy: иначе
    // зелёный Jest ничего не говорит о бэкенде.
    expect(ci).toContain("cargo test --manifest-path src-tauri/Cargo.toml --lib");
    expect(ci).toContain("cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings");
    // На Linux WebKitGTK/GTK не в системе — без них крейт `tauri` не соберётся.
    expect(ci).toContain("libwebkit2gtk-4.1-dev");
  });

  test("Rust-кэш не сохраняется с каждой ветки", () => {
    /*
      Хранилище Actions на Free-плане — 0,5 ГБ, а кэш `target/` и `~/.cargo` на
      трёх ОС занимает сотни мегабайт. Пока сохранялось с любой ветки, квота
      упиралась в потолок и сборки переставали кэшироваться вовсе. Теперь кэш
      пишет только main, а релиз из него только читает.
    */
    expect(ci).toContain("save-if: ${{ github.ref == 'refs/heads/main' }}");
    expect(release).toContain("save-if: false");
  });

  test("версия Node в CI совпадает с engines", () => {
    const engine = String(pkg.engines?.node || "").replace(/^[^\d]*/, "");
    expect(engine).toMatch(/^\d+\.\d+\.\d+/);

    // Кавычки не важны — важно, что версия та же самая.
    const expected = new RegExp(`node-version:\\s*["']?${engine.replace(/\./g, "\\.")}["']?`);
    expect(ci).toMatch(expected);
    expect(release).toMatch(expected);
  });

  test("workflow не сломан форматированием", () => {
    /*
      Полный разбор YAML в тесте недоступен: prettier тянет ESM-парсер, которого
      в jest-окружении нет. Поэтому проверяем то, что ломается на практике и
      видно без парсера: табы (в YAML запрещены), отступы не кратные двум и
      строки, оборванные на двоеточии. Содержимое шагов отдельно проверяется
      тестами ниже.
    */
    [
      ["ci.yml", ci],
      ["release.yml", release],
      ["updater-feed.yml", updaterFeed],
      ["notify-site.yml", notify],
    ].forEach(([name, source]) => {
      expect({ name, tabs: source.includes("\t") }).toEqual({ name, tabs: false });
      const badIndent = source
        .split(/\r?\n/)
        .map((line, index) => ({ line, number: index + 1 }))
        .filter(({ line }) => line.trim() && /^ +/.test(line) && line.match(/^ +/)[0].length % 2 !== 0)
        .map(({ line, number }) => `${name}:${number}: ${line.trim().slice(0, 40)}`);
      expect(badIndent).toEqual([]);
      expect(source.trim().endsWith(":") || source.split(/\r?\n/).length > 10).toBe(true);
    });
  });

  test("все npm-скрипты из workflow существуют", () => {
    const scripts = pkg.scripts || {};
    const referenced = [...new Set([...referencedScripts(ci), ...referencedScripts(release)])];

    expect(referenced.length).toBeGreaterThan(0);
    const missing = referenced.filter((name) => !scripts[name]);
    expect(missing).toEqual([]);
  });

  test("релиз: только по тегу, с проверкой версий", () => {
    expect(release).toContain('tags: ["v*"]');
    expect(release).toContain("GITHUB_REF_NAME");
    expect(release).toContain("package.json");
    // Версия Tauri-сборки берётся из tauri.conf.json и должна совпадать.
    expect(release).toContain("src-tauri/tauri.conf.json");
    expect(release).toContain("contents: write");
  });

  test("релиз собирается только после зелёных тестов", () => {
    expect(release).toContain("npm run lint");
    expect(release).toContain("npm test");
    expect(release).toContain("cargo test --manifest-path src-tauri/Cargo.toml --lib");
    expect(release.indexOf("npm run lint")).toBeLessThan(release.indexOf("tauri-apps/tauri-action"));
    expect(release.indexOf("npm test")).toBeLessThan(release.indexOf("tauri-apps/tauri-action"));
  });

  test("установщики собираются по платформам, а черновик релиза один", () => {
    /*
      Так было сломано на Electron-версии: публиковал каждый job матрицы, и по
      одному тегу выходило три черновика — в каждом только своя платформа. Теперь
      сборку и загрузку делает `tauri-action` по `tagName`: все job'ы пишут в один
      релиз по тегу, а не создают свою копию.
    */
    ["windows-latest", "ubuntu-latest", "macos-latest"].forEach((os) => {
      expect({ os, present: release.includes(os) }).toEqual({ os, present: true });
    });
    expect(release).toContain("tauri-apps/tauri-action");
    expect(release).toContain("releaseDraft: true");
    // Подпись обновлений: без приватного ключа `latest.json` и `.sig` не появятся,
    // и встроенное автообновление не найдёт ни версию, ни файл.
    expect(release).toContain("TAURI_SIGNING_PRIVATE_KEY");
  });

  test("по тегу публикует ровно один workflow", () => {
    /*
      Такой дубль уже жил в репозитории: по тегу запускались «Build and Release»
      и «Release», оба собирали установщики и оба заливали их в один черновик.
      Сборка шла наперегонки, а красным становился тот, кто дошёл вторым, — и по
      логу невозможно было понять, что дело в дубле, а не в сборке. Видно это
      только глазами, поэтому проверяем здесь.
    */
    const files = fs.readdirSync(WORKFLOWS_DIR).filter((name) => /\.ya?ml$/.test(name));
    const publishers = files.filter((name) => {
      const source = workflow(name);
      const onTagPush = /tags:/.test(source);
      const buildsInstallers = /tauri-apps\/tauri-action/.test(source);
      return onTagPush && buildsInstallers;
    });

    expect(publishers).toEqual(["release.yml"]);
  });

  test("фид автообновления собирается после сборок и чинится отдельно", () => {
    /*
      `latest.json` — единственное, что читает установленное приложение, когда
      проверяет обновление. В 4.2.1 файла в релизе не оказалось: его писали все
      три джобы матрицы сразу, и параллельная перезапись оставила ассет
      удалённым — обновление у всех отдавало 404, хотя релиз опубликован.
    */
    expect(release).toContain("includeUpdaterJson: false");
    // `uploadUpdaterJson` — вход из ветки `dev`; `@v0` его не знает и молча
    // пропускает, поэтому фид снова начал бы писаться матрицей (в комментариях
    // имя упомянуто нарочно, поэтому ищем именно использование).
    expect(release).not.toContain("uploadUpdaterJson:");
    expect(release).toContain("uses: ./.github/workflows/updater-feed.yml");
    expect(release).toContain("needs: [verify, publish]");

    // Сборщик живёт отдельно: его же запускают вручную, чтобы починить фид уже
    // собранного релиза без пересборки установщиков.
    expect(updaterFeed).toContain("workflow_call:");
    expect(updaterFeed).toContain("workflow_dispatch:");
    expect(updaterFeed).toContain("gh release upload");
    // Финальная сверка: без неё такой же релиз снова уедет молча.
    expect(updaterFeed).toMatch(/grep -qx 'latest\.json'/);
    // `releases/tags/{tag}` для черновика отдаёт 404 — релиз ищется в списке.
    expect(updaterFeed).toContain("/releases?per_page=100");
  });

  test("после публикации релиза сайт просят пересобраться", () => {
    /*
      Сайт (ose-website) берёт версию, дату и адреса установщиков из последнего
      релиза при своей выкладке, а про сам релиз узнать не может: он выходит
      здесь. Публикация релиза шлёт сайту repository_dispatch, который тот
      слушает (тип события объявлен в его pages.yml). Опечатка в типе события или
      в имени репозитория ничего не ломает — сайт просто никогда не пересоберётся,
      и заметно это будет только по устаревшей версии на странице.
    */
    expect(notify).toContain("release:");
    expect(notify).toContain("types: [published]");
    expect(notify).toContain("repos/Halantar-git/ose-website/dispatches");
    expect(notify).toContain('{"event_type":"app-release"}');
    expect(notify).toContain("SITE_DISPATCH_TOKEN");

    /* Черновик релиза сайту не интересен: releases/latest его не видит, поэтому
       рассылка не должна висеть на создании релиза или на теге. */
    expect(notify).not.toContain("tags:");
    expect(notify).not.toContain("types: [created]");
  });
});
