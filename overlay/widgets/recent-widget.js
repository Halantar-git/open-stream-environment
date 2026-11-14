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
  Recent events widget — list of the latest follows/subs/donations.
*/
(function (root, factory) {
  const BaseWidget =
    typeof module !== "undefined" && module.exports
      ? require("./base-widget")
      : root.OSEWidgets && root.OSEWidgets.BaseWidget;
  const RecentWidget = factory(BaseWidget);

  if (typeof module !== "undefined" && module.exports) {
    module.exports = RecentWidget;
  } else {
    root.OSEWidgets = root.OSEWidgets || {};
    root.OSEWidgets.RecentWidget = RecentWidget;
  }
})(typeof window !== "undefined" ? window : globalThis, function (BaseWidget) {
  "use strict";

  // Twitch присылает продление как `sub` с флагом `resub`; в фильтре это
  // отдельная категория — так же, как в алерт-композиции.
  function eventKind(event) {
    const kind = String((event && event.kind) || "");
    if (kind === "sub" && event && event.resub === true) return "resub";
    return kind;
  }

  class RecentWidget extends BaseWidget {
    onMount() {
      this._applyPerspective();

      this.host = document.createElement("div");
      this.host.className = "widget-recent";
      this.element.appendChild(this.host);

      const { EVENT_TYPES } = this.context;
      this.subscribe(EVENT_TYPES.RECENT_EVENT, () => this.render());
      this.subscribe(EVENT_TYPES.LOCALES, () => this.render());
    }

    onUpdate(prev, next) {
      if (prev.perspective !== next.perspective || prev.perspectiveDirection !== next.perspectiveDirection) {
        this._applyPerspective();
      }
    }

    // Наклон (0–100) из инспектора — тот же приём, что у чата и целей:
    // наклоняется сам элемент, а список внутри остаётся в своих координатах.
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

    render() {
      const { t, state, escapeHtml } = this.context;
      const max = this.config.maxItems || 5;
      const items = this._events(state.recentEvents).slice(0, max);
      const title = this.config.title || t("preview.recentTitle");

      this.host.innerHTML =
        `<div class="widget-recent__title">${escapeHtml(title)}</div>` +
        (items.length
          ? `<div class="widget-recent__list">${items
              .map((e) => `<div class="widget-recent__item"><span class="widget-recent__dot" data-kind="${e.kind}"></span><span>${this._text(e)}</span></div>`)
              .join("")}</div>`
          : `<div class="widget-recent__empty">${t("recent.empty")}</div>`);
    }

    // Фильтр категорий: пустой список — все события. Так из одного виджета
    // получаются «Последние фолловеры» или «Последние донаты».
    _events(list) {
      const kinds = Array.isArray(this.config.kinds) ? this.config.kinds : [];
      const events = Array.isArray(list) ? list : [];
      if (!kinds.length) return events;
      return events.filter((event) => {
        if (!event) return false;
        const kind = eventKind(event);
        // Старая настройка «Подписка» продолжает ловить продления.
        return kinds.indexOf(kind) >= 0 || (kind === "resub" && kinds.indexOf("sub") >= 0);
      });
    }

    _text(evt) {
      const { escapeHtml, formatMoney, t } = this.context;
      const user = `<b>${escapeHtml(evt.user || "")}</b>`;
      switch (evt.kind) {
        case "follow":
          return t("recent.follow", { user });
        case "sub":
          // Продление показываем со стажем: «подписался» и «с нами уже год» —
          // разные события для зрителя и для ленты.
          if (evt.resub || Number(evt.months) > 1) {
            return t("recent.subResub", { user, months: Number(evt.months) || 1 });
          }
          return t("recent.sub", { user });
        case "gift_sub":
          return t("recent.giftSub", { user, amount: evt.amount || "" });
        case "cheer":
          return t("recent.cheer", { user, amount: evt.amount || 0 });
        case "donation":
          return t("recent.donation", { user, amount: formatMoney(evt.amount || 0) });
        case "boosty_sub":
          return t("recent.boostySub", { user });
        case "boosty_resub":
          return t("recent.boostyResub", { user });
        case "raid":
          return t("recent.raid", { user, viewers: evt.viewers || 0 });
        default:
          return user;
      }
    }
  }

  return RecentWidget;
});
