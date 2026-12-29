---
name: ose-release
description: Подготовить и выпустить релиз Open Stream Environment. Использовать, когда владелец явно скомандовал «релизь», «релизим» или «выпускай»: поднять версию, оформить CHANGELOG/commit.txt/discord-update.txt, прогнать гейт и запустить release.bat.
---

# Релиз OSE

Полные правила — в `AGENTS.md` («Релиз», «Нумерация версий», «Ловушки `release.bat`»).
Здесь — порядок действий.

## Когда можно запускать `release.bat`

Только после явной команды владельца («релизь», «релизим», «выпускай»).
Вопрос «выпускаем?» — не команда. Подготовить дерево можно заранее.

## 1. Версия

- Текущая — в `package.json`.
- Следующая — по схеме с **одной цифрой** в каждой части:
  `4.7.8 → 4.7.9 → 4.8.0 → 4.8.1` (никаких `4.7.10`).
- Если владелец назвал версию явно — берётся она.

## 2. Поднять версию везде

- `package.json`, `package-lock.json` (верхнее `version` и `packages[""].version`):
  `npm version X.Y.Z --no-git-tag-version`.
- `src-tauri/tauri.conf.json` — поле `version` (release.bat синхронизирует сам).
- `src-tauri/Cargo.toml` и `src-tauri/Cargo.lock` — корневой пакет
  `open-stream-environment` (release.bat их не трогает).
- `README.md` — `Current version: **X.Y.Z**.`, `README.ru.md` — `Текущая версия: **X.Y.Z**.`.

## 3. Заметки

- `CHANGELOG.md`: `## [Unreleased]` → `## [X.Y.Z] — YYYY-MM-DD` (сегодняшняя
  дата), разделы `Added`/`Changed`/`Fixed` по смыслу. Проверяет `tests/changelog.test.js`.
- `commit.txt` (gitignored): `Релиз vX.Y.Z: краткое описание` + пункты.
- `discord-update.txt` (gitignored): заметки для сообщества. Помни: `release.bat`
  заменяет **все** подстроки вида `X.Y.Z`, поэтому никаких точек-чисел
  (`127.0.0.1`, версии, порты) в тексте.

## 4. Гейт

```sh
npm test
npm run lint
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

Всё должно быть зелёным. В `git status` — только файлы версии/заметок
(`release.bat` делает `git add .`).

## 5. Запуск

```sh
echo X.Y.Z| ./release.bat
```

Скрипт сам коммитит, пушит `main` и ставит тег `vX.Y.Z`.
После push проверь workflow `Release` (`gh` может не быть — можно через
GitHub API): джоба `macos-latest` иногда долго ждёт раннер; если висит в
`queued` больше ~15 минут — отмени run и сделай `rerun-failed-jobs`.
Напомни владельцу: черновик релиза публикуется вручную, и только после
публикации срабатывает уведомление в Discord (вебхук GitHub с суффиксом
`/github`) и `notify-site`.
