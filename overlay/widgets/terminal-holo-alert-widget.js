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
  WidgetTerminalHoloAlert — событие как вывод команды в терминале.

  Вместо карточки с иконкой — окно консоли: строка команды `$ sudo apt
  install donation`, затем ответ `[OK] Received 500 RUB from Username` и
  сообщение зрителя `[MSG]: "..."`. Строки печатаются посимвольно, как в
  старом терминале; каретка мигает в конце.

  Очередь играет события по одному, панель невидима до первого алерта.
  Тема изолирована жёстко: на чужой теме не поднимается ни DOM, ни подписки.
*/
(function (root, factory) {
  const BaseWidget =
    typeof module !== "undefined" && module.exports
      ? require("./base-widget")
      : root.OSEWidgets && root.OSEWidgets.BaseWidget;
  const WidgetTerminalHoloAlert = factory(BaseWidget);

  if (typeof module !== "undefined" && module.exports) {
    module.exports = WidgetTerminalHoloAlert;
  } else {
    root.OSEWidgets = root.OSEWidgets || {};
    root.OSEWidgets.WidgetTerminalHoloAlert = WidgetTerminalHoloAlert;
  }
})(typeof window !== "undefined" ? window : globalThis, function (BaseWidget) {
  "use strict";

  const DEFAULT_BG = "rgba(13, 17, 23, 0.95)";
  const DEFAULT_BORDER = "1px solid #30363d";
  const DEFAULT_GLOW = "0 0 18px rgba(0, 255, 102, 0.25)";
  const DEFAULT_TEXT = "#c9d1d9";
  const DEFAULT_MUTED = "#8b949e";
  const DEFAULT_PROMPT = "#00ff66";
  const DEFAULT_ACCENT = "#58a6ff";
  const DEFAULT_ERROR = "#ff3333";

  // Скорость печати: 16 мс на такт — быстро, но эффект виден.
  const TYPE_MS = 16;
  // Пределы из инспектора: мусор в конфиге не должен подвесить печать.
  const MAX_TYPE_MS = 200;

  function clampTypeMs(value) {
    const n = Math.floor(Number(value));
    if (!Number.isFinite(n) || n < 0) return TYPE_MS;
    return Math.min(MAX_TYPE_MS, n);
  }

  // Команда, которой «устанавливается» событие — своя для каждого вида.
  const COMMANDS = {
    donation: "sudo apt install donation",
    follow: "sudo apt install follow",
    sub: "sudo apt install subscription",
    gift_sub: "sudo apt install subscription --gift",
    cheer: "sudo apt install bits",
    reward: "sudo apt install reward",
    boosty_sub: "sudo apt install boosty",
    boosty_resub: "sudo apt install boosty --renew",
    wheel_start: "sudo apt install giveaway",
    wheel_winner: "sudo apt install giveaway --winner",
    ai: "sudo apt install ai-voice",
    raid: "sudo apt install raid --incoming",
    hype_train: "sudo apt install hype-train --boost",
  };

  class WidgetTerminalHoloAlert extends BaseWidget {
    constructor(config, context) {
      super(config, context);
      this.theme = (context && (context.theme || context.activeThemeId)) || "";

      this.textColor = DEFAULT_TEXT;
      this.mutedColor = DEFAULT_MUTED;
      this.promptColor = DEFAULT_PROMPT;
      this.accentColor = DEFAULT_ACCENT;
      this.errorColor = DEFAULT_ERROR;

      this.host = null;
      this.queue = [];
      this.playing = false;
      this.typeTimer = null;
      this.cardEl = null;
    }

    onMount() {
      // Жёсткая привязка к теме: на чужой не строим DOM и не подписываемся.
      if (this.theme !== "terminal") return;

      this._readColors();
      this.element.classList.add("terminal-surface");
      this._applySurface();
      this._applyCrt();
      this._applyCrtFont();
      // Скрыт до первого алерта — окно не должно висеть на экране.
      this.element.style.opacity = "0";

      this.host = document.createElement("div");
      this.host.className = "terminal-window";
      this.element.appendChild(this.host);

      this.subscribe(this.context.EVENT_TYPES.ALERT, (alert) => this.queueAlert(alert));
    }

    onUnmount() {
      this._stopTyping();
      this.queue = [];
      this.playing = false;
      this.cardEl = null;
      if (this.element) this.element.innerHTML = "";
      this.host = null;
    }

    onUpdate() {
      // `syncLayout` присылает новый снимок на каждое событие, и BaseWidget
      // заново ставит процентную высоту. Возвращаем уже замеренную под текст,
      // а не меряем заново: иначе окно сжималось бы к ещё не напечатанному
      // тексту и догоняло печать.
      if (this.playing && this._cardHeight > 0) {
        this.element.style.height = this._cardHeight + "px";
      }
      this._applyCrt();
      this._applyCrtFont();
    }

    _readColors() {
      const read = this.context.readCssVar;
      this.textColor = (read && read("--md-on-surface")) || DEFAULT_TEXT;
      this.mutedColor = (read && read("--md-on-surface-variant")) || DEFAULT_MUTED;
      this.promptColor = (read && read("--term-prompt")) || DEFAULT_PROMPT;
      this.accentColor = (read && read("--term-accent")) || DEFAULT_ACCENT;
      this.errorColor = (read && read("--term-error")) || DEFAULT_ERROR;
    }

    _applySurface() {
      const read = this.context.readCssVar;
      const style = this.element.style;
      // Панель растёт под текст плавно, а не скачком.
      style.transition = "height 180ms ease-out";

      style.backgroundColor = (read && read("--panel-bg")) || DEFAULT_BG;
      style.backgroundImage = "none";
      style.backdropFilter = "none";
      style.webkitBackdropFilter = "none";
      style.border = (read && read("--panel-border")) || DEFAULT_BORDER;
      style.borderRadius = (read && read("--panel-radius")) || "6px";
      style.boxShadow = (read && read("--panel-glow")) || DEFAULT_GLOW;
    }

    // Сканлайны CRT снимаются тумблером в инспекторе: на мелком тексте
    // алерта в эфире они иногда съедают читаемость.
    _applyCrt() {
      const on = this.config.crt !== false;
      if (this.element && this.element.dataset) {
        this.element.dataset.crt = on ? "on" : "off";
      }
    }

    _applyCrtFont() {
      if (!this.element || !this.element.classList) return;
      this.element.classList.toggle("is-crt-font", this.config.crtFont === true);
    }

    // Строка состояния карточки: пока строки набираются — `-- INSERT --`,
    // после — `exit 0`. Тот же язык, что у чата и цели: видно, что вывод
    // закончен, а не оборвался.
    _setStatus(card, typing) {
      const el = card && card._statusEl;
      if (!el) return;
      const escapeHtml = this.context.escapeHtml || ((value) => String(value));
      const flag = typing ? "-- INSERT --" : "exit 0";
      el.innerHTML =
        `<span class="terminal-status__flag">${flag}</span>` +
        `<span class="terminal-status__spacer">${escapeHtml(BaseWidget.clockTime())}</span>`;
    }

    // ---- очередь ----

    queueAlert(alert) {
      if (!alert) return;
      this.queue.push(alert);
      if (!this.playing) this.drain();
    }

    drain() {
      const alert = this.queue.shift();
      if (!alert) {
        this.playing = false;
        this.cardEl = null;
        this._cardHeight = 0;
        this.element.style.opacity = "0";
        this.element.style.height = this.geometry.h + "%";
        return;
      }
      this.playing = true;
      // Каждый алерт заново считает высоту: предыдущий мог растянуть панель.
      this.element.style.height = this.geometry.h + "%";

      const card = this.buildCard(alert);
      this.cardEl = card;
      this.host.appendChild(card);
      this.element.style.opacity = "1";
      // Высоту меряем сразу по полному тексту: окно успевает вырасти до
      // того, как напечатается первая строка.
      this._prepareHeight(card);

      // Вспышка рамки при появлении: окно «включается», как терминал.
      this.element.classList.remove("is-booting");
      // Перезапуск CSS-анимации: без пересчёта класс не даёт нового цикла.
      void this.element.offsetWidth;
      this.element.classList.add("is-booting");
      this.later(() => {
        if (this.element) this.element.classList.remove("is-booting");
      }, 450);

      if (card.animate) {
        card.animate(
          [
            { opacity: 0, transform: "translateY(6px)" },
            { opacity: 1, transform: "translateY(0)" },
          ],
          { duration: 160, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" },
        );
      }

      this._setStatus(card, true);
      this._typeLines(card, () => {
        this._setStatus(card, false);
        const holdMs = alert.durationMs || 5000;
        this.later(() => {
          if (card.animate) {
            card.animate([{ opacity: 1 }, { opacity: 0 }], {
              duration: 120,
              easing: "ease-in",
              fill: "forwards",
            });
          }
          this.later(() => {
            card.remove();
            this.drain();
          }, 120);
        }, holdMs);
      });
    }

    // ---- содержимое ----

    kindLabel(alert) {
      const { t } = this.context;
      switch (alert.kind) {
        case "follow": return t("alert.follow");
        case "sub":
          return Number(alert.months) > 1
            ? t("alert.resubMonths", { months: alert.months })
            : t("alert.sub");
        case "gift_sub": return t("alert.giftSub", { count: alert.count || 1 });
        case "cheer": return t("alert.cheer");
        case "donation": return t("alert.donation");
        case "ai": return t("alert.ai");
        case "boosty_sub": return t("alert.boostySub");
        case "boosty_resub": return t("alert.boostyResub");
        case "wheel_start": return t("alert.wheelStart");
        case "wheel_winner": return t("alert.wheelWinner");
        case "reward": return t("alert.reward");
        case "raid": return t("alert.raid");
        case "hype_train": return t("alert.hypeTrain");
        default: return "";
      }
    }

    formatAmount(alert) {
      const { t, formatMoney, currencySymbol } = this.context;
      if (alert.kind === "cheer") return t("alert.cheerBits", { amount: alert.amount });
      if (alert.kind === "donation") return `${formatMoney(alert.amount)} ${currencySymbol(alert.currency || "RUB")}`;
      if (alert.kind === "boosty_sub" || alert.kind === "boosty_resub") {
        return alert.amount ? `${formatMoney(alert.amount)} ${currencySymbol(alert.currency || "RUB")}` : "";
      }
      return "";
    }

    // Пары «что пришло» для строки ответа терминала.
    responseParts(alert) {
      const { t } = this.context;
      const amount = this.formatAmount(alert);
      const user = alert.user || "";

      switch (alert.kind) {
        case "donation":
          return { ok: true, text: `Received ${amount} from ${user}` };
        case "cheer":
          return { ok: true, text: `Received ${amount} from ${user}` };
        case "follow":
          return { ok: true, text: `New follower: ${user}` };
        case "sub":
          return { ok: true, text: `${this.kindLabel(alert)}: ${user}` };
        case "gift_sub":
          return { ok: true, text: `${this.kindLabel(alert)}: ${user}` };
        case "reward":
          return { ok: true, text: `${t("alert.reward")}: ${user}` };
        case "boosty_sub":
        case "boosty_resub":
          return { ok: true, text: amount ? `Received ${amount} from ${user}` : `${this.kindLabel(alert)}: ${user}` };
        case "slot_result":
          return t("alert.slot");
        case "wheel_start":
          return { ok: true, text: t("alert.wheelStartMessage", { command: alert.command || "" }) };
        case "wheel_winner":
          return { ok: true, text: `${t("alert.wheelWinner")}: ${user}` };
        case "raid":
          return {
            ok: true,
            text: `${t("alert.raid")}: ${user} · ${t("alert.raidViewers", { viewers: alert.viewers || 0 })}`,
          };
        case "hype_train":
          // Автора у поезда нет — строка ответа говорит только об уровне.
          return { ok: true, text: t("alert.hypeTrainLevel", { level: alert.level || 1 }) };
        case "ai":
          return { ok: true, text: `${t("alert.ai")}: ${user}` };
        default:
          return { ok: true, text: `${this.kindLabel(alert)}: ${user}` };
      }
    }

    buildCard(alert) {
      const { escapeHtml } = this.context;

      const command = COMMANDS[alert.kind] || "sudo apt install event";
      const response = this.responseParts(alert);
      const message = (alert.message || "").trim();
      const music = (alert.musicTitle || "").trim();

      const card = document.createElement("div");
      card.className = "terminal-window";
      // Карточка не тянется на всю панель: её высоту задаёт текст, а
      // `_prepareHeight` подгоняет под него саму панель.
      card.style.cssText = "height:auto;flex:0 0 auto;width:100%;min-width:0;";

      const tab = document.createElement("div");
      tab.className = "terminal-tab";
      tab.innerHTML =
        '<span class="terminal-tab__prompt">root@ose-alert:~#</span>' +
        `<span class="terminal-tab__title">${escapeHtml(this.kindLabel(alert))}</span>` +
        '<span class="terminal-tab__dots"><i class="terminal-tab__dot"></i><i class="terminal-tab__dot"></i><i class="terminal-tab__dot"></i></span>';
      card.appendChild(tab);

      const body = document.createElement("div");
      body.className = "terminal-body";
      body.style.cssText = "gap:1px;padding:5px 9px 7px;flex:0 0 auto;overflow:visible;";
      card.appendChild(body);

      // Строка состояния под телом — как в остальных окнах темы.
      const status = document.createElement("div");
      status.className = "terminal-status";
      card.appendChild(status);
      card._statusEl = status;

      const prompt =
        '<span class="terminal-prompt">visitor@ose-alert:~$ </span>';
      const lines = [
        {
          text: command,
          html: `${prompt}<span style="color:${this.textColor};">${escapeHtml(command)}</span>`,
          prompt: true,
        },
        {
          text: `[OK] ${response.text}`,
          html:
            `<span style="color:${this.promptColor};">[OK]</span> ` +
            `<span style="color:${this.textColor};">${escapeHtml(response.text)}</span>`,
        },
      ];

      // Время в окне — как `date` в логе, приглушённо справа.
      if (message) {
        lines.push({
          text: `[MSG]: "${message}"`,
          html:
            `<span style="color:${this.accentColor};">[MSG]</span>: ` +
            `<span style="color:${this.mutedColor};">"${escapeHtml(message)}"</span>`,
        });
      }
      if (music) {
        lines.push({
          text: `[MUSIC]: ${music}`,
          html:
            `<span style="color:${this.accentColor};">[MUSIC]</span>: ` +
            `<span style="color:${this.mutedColor};">${escapeHtml(music)}</span>`,
        });
      }

      const rows = lines.map((line) => {
        const row = document.createElement("div");
        row.className = "terminal-alert__line";
        row.style.cssText =
          "font-family:var(--font-mono);font-size:12px;line-height:1.35;" +
          "white-space:pre-wrap;overflow-wrap:anywhere;word-break:break-word;";
        row.dataset.html = line.html;
        row.dataset.plain = line.text;
        // Приглашение — отдельным узлом: печать идёт только по команде, а знак
        // стоит на месте с первого кадра, как в настоящем шелле.
        if (line.prompt) {
          const promptEl = document.createElement("span");
          promptEl.className = "terminal-prompt";
          promptEl.textContent = "visitor@ose-alert:~$ ";
          row._promptEl = promptEl;
        }
        row.innerHTML = "";
        body.appendChild(row);
        return row;
      });

      card.dataset.rows = "1";
      card._rows = rows;
      return card;
    }

    // Печать строк посимвольно: символы берём из готовой разметки строки,
    // поэтому цветные метки `[OK]`/`[MSG]` появляются вместе с текстом.
    _typeLines(card, done) {
      this._stopTyping();
      const rows = card._rows || [];
      if (!rows.length) {
        done();
        return;
      }

      const reduceMotion =
        typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
      const typeMs = clampTypeMs(this.config.typeMs);
      if (reduceMotion || typeMs === 0) {
        rows.forEach((row) => {
          row.innerHTML = row.dataset.html;
        });
        done();
        return;
      }

      let rowIndex = 0;
      let charIndex = 0;
      let textEl = null;

      // Каретка печати — один блок на всё окно: пока строка печатается, она
      // стоит в её конце; после последней строки остаётся мигать.
      const caret = document.createElement("span");
      caret.className = "terminal-type-caret";

      const startRow = (row) => {
        row.innerHTML = "";
        if (caret.parentNode) caret.parentNode.removeChild(caret);
        if (row._promptEl) row.appendChild(row._promptEl);
        textEl = document.createElement("span");
        textEl.style.color = this.textColor;
        row.appendChild(textEl);
        row.appendChild(caret);
        charIndex = 0;
      };

      startRow(rows[0]);

      const step = () => {
        const row = rows[rowIndex];
        if (!row) {
          this._stopTyping();
          done();
          return;
        }
        const plain = row.dataset.plain || "";
        charIndex = Math.min(plain.length, charIndex + 2);
        if (textEl) textEl.textContent = plain.slice(0, charIndex);
        if (charIndex >= plain.length) {
          // Строка допечатана — подменяем на цветную разметку. Высота уже
          // замерена по всему тексту, так что окно не догоняет печать.
          row.innerHTML = row.dataset.html;
          rowIndex += 1;
          charIndex = 0;
          if (rowIndex < rows.length) {
            startRow(rows[rowIndex]);
          } else {
            // Каретка остаётся мигать в конце последней строки.
            if (caret.parentNode) caret.parentNode.removeChild(caret);
            row.appendChild(caret);
            this._stopTyping();
            done();
          }
        }
      };

      this.typeTimer = setInterval(step, typeMs);
    }

    _stopTyping() {
      if (this.typeTimer) {
        clearInterval(this.typeTimer);
        this.typeTimer = null;
      }
    }

    // Высоту меряем по полному тексту ещё до печати: строки на этот момент
    // пустые, и окно иначе росло бы вслед за символами — текст вылезал бы за
    // край, пока панель догоняет печать. Временно показываем финальную
    // разметку всех строк, меряем и снова очищаем их под посимвольный вывод.
    _prepareHeight(card) {
      if (!this.element || !card) return;
      const rows = card._rows || [];
      rows.forEach((row) => {
        row.innerHTML = row.dataset.html;
      });
      const height = this._measureHeight(card, rows);
      rows.forEach((row) => {
        row.innerHTML = "";
      });
      this._cardHeight = height;
    }

    // Панель растёт под сообщение, как в виджете UEC-перевода: сначала замер по
    // содержимому, затем высота до нижней границы экрана, а если и так не
    // влезает — уплотняем текст, а не режем его краем панели.
    _measureHeight(card, rows) {
      if (!this.element || !card) return 0;
      const viewport =
        typeof window !== "undefined" && Number(window.innerHeight) > 0
          ? Number(window.innerHeight)
          : 1080;
      const top = (Number(this.geometry.y) / 100) * viewport;

      const style = this.element.style;
      // Переход высоты нужен только для анимации роста, но во время него
      // `clientHeight` отдаёт промежуточное значение — база вышла бы от
      // предыдущего алерта. Ставим её мгновенно, без перехода.
      const previousTransition = style.transition;
      style.transition = "none";
      style.height = this.geometry.h + "%";
      const base = this.element.clientHeight || 100;
      const maxHeight = Math.max(base, viewport - top - 8);

      // Замер: у auto-высоты содержимое не поджимается flex-родителем.
      const measure = () => {
        const previous = style.height;
        style.height = "auto";
        const needed = card.scrollHeight || card.offsetHeight || 0;
        style.height = previous;
        return needed;
      };

      let needed = measure();
      if (!needed) {
        style.height = this.geometry.h + "%";
        style.transition = previousTransition;
        return 0;
      }

      // Не влезает до края экрана — сначала пробуем помельче, а не обрезать.
      const dense = needed + 12 > maxHeight;
      (rows || []).forEach((row) => {
        row.style.fontSize = dense ? "11px" : "12px";
      });
      if (dense) needed = measure();

      style.height = Math.min(Math.max(base, needed + 12), maxHeight) + "px";

      // Замер может недосчитать пару пикселей (переносы, отступы): растим по факту.
      for (let attempt = 0; attempt < 3; attempt++) {
        const overflow = this.element.scrollHeight - this.element.clientHeight;
        if (!Number.isFinite(overflow) || overflow <= 0) break;
        const current = Number.parseFloat(style.height) || 0;
        const next = Math.min(current + overflow + 2, maxHeight);
        if (next <= current) break;
        style.height = next + "px";
      }

      const final = Number.parseFloat(style.height) || base;

      // Анимация роста: окно стартует от базовой высоты и плавно идёт к
      // итоговой. Обе правки в одном задании браузер склеил бы, поэтому
      // между ними заставляем его пересчитать раскладку.
      style.height = base + "px";
      void this.element.offsetWidth;
      style.transition = previousTransition;
      style.height = final + "px";

      return final;
    }
  }

  return WidgetTerminalHoloAlert;
});
