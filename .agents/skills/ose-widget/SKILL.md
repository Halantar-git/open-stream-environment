---
name: ose-widget
description: Добавить или изменить встроенный виджет Open Stream Environment: каталог, пиктограмма и превью на канвасе, класс виджета в оверлее, инспектор, локали, справка и тесты. Использовать при работе с виджетами и их настройками.
---

# Новый встроенный виджет OSE

Общие правила — в `AGENTS.md`; здесь порядок, чтобы ничего не забыть.

## 1. Каталог

`shared/widget-catalog.js`:

- новый тип — в блок **своей темы** (порядок блоков: общие 2D → Orbital/свои →
  Star Citizen (Grim HEX) → Nuclear → Cobra Mk II → TESO → Wardogs →
  Material You → Pixel Perfect → DonateX), а **не в конец файла**;
- `label`, `description`, `icon: "widgetXxx"`, `defaultConfig`, `defaultGeometry`
  (проценты холста), `minW`/`minH`; при необходимости `themes`/`dimension`/`theme`;
- после правок: `node src-tauri/tools/build-widget-catalog.mjs`
  (обновляет `src-tauri/catalog_data.json`; для сборки debug-бинарника
  `catalog_data.json` вкомпилирован — новую сборку/проверку делать после
  пересборки Rust, если проверяешь живой бинарник).

## 2. Пиктограммы

- `shared/icons.js`: ключ `widgetXxx` — SVG 24×24 в общем штрихе файла
  (`${stroke}`, `viewBox="0 0 24 24"`).
- Если у виджета свой вид алерта — `ICONS["<kind>"]` (алертные виджеты всех тем
  берут значок по `alert.kind`).
- Каталог, строка слоя и подпись на канвасе берут иконку по `icon` из каталога;
  без неё — пустая заглушка. Проверяет `tests/widget-catalog.test.js`.

## 3. Класс и регистрация в оверлее

- `overlay/widgets/<name>-widget.js`, наследник `BaseWidget`; экспорт
  `module.exports`/`OSEWidgets` как у существующих.
- Регистрация: `overlay/overlay.js` (`manager.register`) и
  `overlay/scene-canvas.js` (сцены с раскладкой виджетов).
- Если виджету нужен новый кадр шины: добавь тип в `shared/events.js` **и**
  `src-tauri/src/protocol.rs` одинаковой строкой, затем
  `node src-tauri/tools/build-api-events.mjs` (обновит `docs/api.md`).
- Серверные команды (`CMD_*`) обрабатываются в `src-tauri/src/server/commands.rs`
  (или `remote.rs` для `REMOTE_ACTION`).

## 4. Оформление и редактор

- `shared/widgets.css`: панель из токенов темы (`--panel-*`, `--md-*`), шрифт
  `--font-display`, скругления; для `[data-decoration="terminal"]`,
  `retrowave` и т.п. — свои черты, как у остальных виджетов.
- Превью на канвасе: `case "<type>"` в `buildPreviewHtml`
  (`control/modules/canvas-editor.js`) — виджет должен читаться, а не быть
  пустой рамкой.
- Инспектор: `control/modules/properties-panel.js` (поля `p*`, `wireSwitch`,
  `send` при изменении) и при необходимости `control/control.css`.
- Настройки: подписи — из `shared/locales/ru.json` и `en.json` (ключи
  `widgets.<type>`, `widgets.<type>Desc`, `properties.*`, `alert.*`,
  `ticker.*`), словари синхронны по ключам и `{{…}}`.

## 5. Справка и релизные заметки

- `help.widgets.pN` в обеих локалях + пункт в `control/modules/help-panel.js`
  секции `widgets` — в **той же работе** (см. `AGENTS.md`, «Справка»).
- `CHANGELOG.md` — запись в `## [Unreleased]`.

## 6. Проверка

- `tests/<name>-widget.test.js` — юнит-тесты логики класса (через заглушки
  `BaseWidget`/шины, как в существующих тестах виджетов).
- `npm test`, `npm run lint`; при правках Rust —
  `cargo test --manifest-path src-tauri/Cargo.toml --lib` и `cargo clippy`.
- Живые данные пользователя (`config/local-db.json`, `config.json`) не
  коммитить; тестовые правки после проверки откатывать.
