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
  Goal + Hype Train widget — одна панель на два события.

  Обычно это цель доната; когда Twitch запускает Hype Train, панель
  переключается на поезд (уровень, шкала до следующего, таймер) и возвращается
  к цели, когда поезд заканчивается. Отдельное место на экране под поезд не
  нужно, а зритель видит, что происходит прямо сейчас.

  Дизайн панели не свой: комбо монтирует **цель темы** — ту же, что стоит
  отдельным виджетом (`terminal-goal`, `grimhex-goal`, `cobra-goal`, …), — и
  подменяет ей данные. Поэтому в Terminal это окно с ASCII-шкалой, в Grim HEX —
  неоновые секторы, в Material You — градиентная пилюля, и так во всех темах.
  Если у темы своей цели нет, берётся обычная `goal`.

  Данные поезда отдаются цели как обычная цель: `current` — прогресс уровня,
  `target` — порог уровня, а уровень и таймер дописываются в заголовок:
  у оформления цели нет отдельных полей под них.

  Оба состояния приходят с сервера: цель — в снимке и `goal_update`, поезд — в
  снимке и `hype_train`. Поэтому перезагрузка источника в OBS посреди поезда
  не сбивает режим.
*/
(function (root, factory) {
  const BaseWidget =
    typeof module !== "undefined" && module.exports
      ? require("./base-widget")
      : root.OSEWidgets && root.OSEWidgets.BaseWidget;
  const GoalHypeWidget = factory(BaseWidget);

  if (typeof module !== "undefined" && module.exports) {
    module.exports = GoalHypeWidget;
  } else {
    root.OSEWidgets = root.OSEWidgets || {};
    root.OSEWidgets.GoalHypeWidget = GoalHypeWidget;
  }
})(typeof window !== "undefined" ? window : globalThis, function (BaseWidget) {
  "use strict";

  // Остаток до сброса поезда: `expires_at` — ISO-время от Twitch.
  function timeLeft(expiresAt) {
    const at = Date.parse(String(expiresAt || ""));
    if (!Number.isFinite(at)) return "";
    const seconds = Math.max(0, Math.floor((at - Date.now()) / 1000));
    return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  }

  // Цель каждой темы. Тема без своей цели получает обычный `goal`.
  const THEME_GOALS = {
    terminal: { global: "WidgetTerminalGoal", module: "./terminal-goal-widget" },
    grimhex: { global: "WidgetGrimHexGoal", module: "./grimhex-goal-widget" },
    nuclear: { global: "WidgetNuclearGoal", module: "./nuclear-goal-widget" },
    "cobra-mk2": { global: "WidgetCobraGoal", module: "./cobra-goal-widget" },
    "teso-seal": { global: "WidgetTesoGoal", module: "./teso-goal-widget" },
    wardogs: { global: "WidgetWardogsGoal", module: "./wardogs-goal-widget" },
    nebula: { global: "WidgetMd3Goal", module: "./md3-goal-widget" },
    pixel: { global: "WidgetPixelGoal", module: "./pixel-goal-widget" },
    retrowave: { global: "WidgetRetrowaveGoal", module: "./retrowave-goal-widget" },
    sf: { global: "WidgetSfGoal", module: "./sf-goal-widget" },
  };

  // В Node (тесты) классы подтягиваются статически; в браузере они уже лежат
  // в `OSEWidgets`, потому что скрипты виджетов грузятся до оверлея.
  const NODE_GOAL_CLASSES =
    typeof module !== "undefined" && module.exports
      ? {
          terminal: require("./terminal-goal-widget"),
          grimhex: require("./grimhex-goal-widget"),
          nuclear: require("./nuclear-goal-widget"),
          "cobra-mk2": require("./cobra-goal-widget"),
          "teso-seal": require("./teso-goal-widget"),
          wardogs: require("./wardogs-goal-widget"),
          nebula: require("./md3-goal-widget"),
          pixel: require("./pixel-goal-widget"),
          retrowave: require("./retrowave-goal-widget"),
          sf: require("./sf-goal-widget"),
          default: require("./goal-widget"),
        }
      : null;

  class GoalHypeWidget extends BaseWidget {
    constructor(config, context) {
      super(config, context);
      this.theme = (context && (context.theme || context.activeThemeId)) || "";

      this.host = null;
      // Вложенная цель темы: она и есть оформление панели.
      this.renderer = null;
      // Состояние для неё: копия общего, где `goal` подменяется поездом.
      this._rendererState = null;
    }

    onMount() {
      this._applyPerspective();

      this.host = document.createElement("div");
      this.host.style.cssText = "position:absolute;inset:0;";
      this.element.appendChild(this.host);

      this._rendererState = Object.assign({}, this.context.state, {
        goal: (this.context.state && this.context.state.goal) || {},
      });

      const GoalClass = this._goalClass();
      if (GoalClass) {
        this.renderer = new GoalClass(
          {
            id: this.id ? `${this.id}-goal` : null,
            type: "goal",
            x: 0,
            y: 0,
            w: 100,
            h: 100,
            z: 0,
            visible: true,
            renderType: "2d",
            config: this._rendererConfig(),
          },
          Object.assign({}, this.context, {
            theme: this.theme,
            activeThemeId: this.theme || this.context.activeThemeId,
            state: this._rendererState,
          }),
        );
        this.renderer.mount(this.host);
      }

      const { EVENT_TYPES } = this.context;
      this.subscribe(EVENT_TYPES.GOAL_UPDATE, () => this.render());
      this.subscribe(EVENT_TYPES.HYPE_TRAIN_UPDATE, () => this.render());
      this.subscribe(EVENT_TYPES.LOCALES, () => this.render());
      // Таймер в заголовке поезда идёт сам: событий в этот момент нет.
      this.every(() => this._tickTimer(), 1000);
      this.render();
    }

    onUnmount() {
      if (this.renderer) {
        this.renderer.unmount();
        this.renderer = null;
      }
      this._rendererState = null;
      this.host = null;
    }

    onUpdate(prev, next) {
      if (prev.perspective !== next.perspective || prev.perspectiveDirection !== next.perspectiveDirection) {
        this._applyPerspective();
      }
      if (!this.renderer) return;
      // Оформление и настройки живут во вложенной цели: передаём их ей, чтобы
      // фон, проценты и терминальный вид менялись без пересоздания виджета.
      this.renderer.update({ config: this._rendererConfig(next) });
      this.render();
    }

    // Конфиг для цели темы. Наклон делает сам комбо: двумя наклонами панель
    // висела бы под двойным углом.
    _rendererConfig(config = this.config) {
      return Object.assign({}, config, { perspective: 0 });
    }

    _goalClass() {
      const entry = THEME_GOALS[this.theme];
      if (NODE_GOAL_CLASSES) {
        return (entry && NODE_GOAL_CLASSES[this.theme]) || NODE_GOAL_CLASSES.default;
      }
      const registry = typeof window !== "undefined" && window.OSEWidgets;
      const themed = entry && registry && registry[entry.global];
      return themed || (registry && registry.GoalWidget) || null;
    }

    // Наклон (0–100) и направление из инспектора — как у целей и лент.
    _applyPerspective() {
      const value = Math.max(0, Math.min(100, Number(this.config.perspective) || 0));
      if (!value) {
        this._setTilt("");
        return;
      }
      const magnitude = value * 0.15; // 0 .. 15deg
      const direction = this.config.perspectiveDirection || "left";
      let ry = -magnitude;
      let rx = magnitude * 0.2;
      if (direction === "right") {
        ry = magnitude;
      } else if (direction === "up") {
        ry = 0;
        rx = magnitude;
      } else if (direction === "down") {
        ry = 0;
        rx = -magnitude;
      }
      this._setTilt(`perspective(1200px) rotateY(${ry}deg) rotateX(${rx}deg)`);
    }

    // Режим выбирает серверное состояние поезда: оно же возвращает цель,
    // когда Twitch присылает `end`.
    render() {
      const state = this.context.state || {};
      const train = state.hypeTrain;
      const active = Boolean(train && train.active);
      const goal = active ? this._trainAsGoal(train) : state.goal || {};
      this._rendererState.goal = goal;

      const renderer = this.renderer;
      if (!renderer) return;
      // Процент у поезда нужен всегда: по нему видно, сколько до уровня.
      renderer.config.showPercentage = active ? true : !!this.config.showPercentage;
      if (typeof renderer._updateDom === "function") renderer._updateDom();
      else renderer.render();
    }

    // Данные поезда в форме обычной цели: шкала — прогресс уровня, суммы —
    // прогресс и порог. Уровень и таймер живут в заголовке.
    _trainAsGoal(train) {
      const { t } = this.context;
      const level = Number(train.level) || 1;
      const time = this.config.showTimer === false ? "" : timeLeft(train.expiresAt);
      let title = `${t("hypeTrain.title")} · ${t("hypeTrain.level", { level })}`;
      if (time) title += ` · ${time}`;
      return {
        title,
        current: Number(train.progress) || 0,
        target: Number(train.goal) || 0,
        currency: "",
      };
    }

    _tickTimer() {
      if (this.config.showTimer === false) return;
      const train = this.context.state.hypeTrain;
      if (!train || !train.active) return;
      this.render();
    }
  }

  return GoalHypeWidget;
});
