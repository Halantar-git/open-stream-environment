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
  Web Remote / Stream Deck — mobile quick-action pad.

  Connects to the same WebSocket bus as the overlay and control panel, sends
  `REMOTE_ACTION` commands, and reflects the server state (themes + death
  counter). Auto-reconnects when the phone screen locks or the Wi-Fi blips.
*/
(function () {
  const EVENT_TYPES = (window.SharedEvents && window.SharedEvents.EVENT_TYPES) || {
    REMOTE_ACTION: "remote_action",
    STATE: "state",
    THEME_UPDATE: "theme_update",
    DEATH_COUNT_UPDATE: "death_count_update",
    CAMERA_ANGLE_UPDATE: "camera_angle_update",
    CAMERA_FILTER_UPDATE: "camera_filter_update",
    WHEEL_CONFIG: "wheel_config",
    WHEEL_SPEED_CONFIG: "wheel_speed_config",
    GIVEAWAY_UPDATE: "giveaway_update",
    GIVEAWAY_PARTICIPANTS: "giveaway_participants",
    CHAT_MESSAGE: "chat_message",
    CHAT_SENT: "chat_sent",
    LOCALES: "locales",
    CMD_SET_WHEEL_CONFIG: "cmd_set_wheel_config",
    CMD_SET_WHEEL_SPEED_CONFIG: "cmd_set_wheel_speed_config",
    CMD_SET_GIVEAWAY_ELIMINATION: "cmd_set_giveaway_elimination",
    CMD_ADD_GIVEAWAY_PARTICIPANT: "cmd_add_giveaway_participant",
    CMD_REMOVE_GIVEAWAY_PARTICIPANT: "cmd_remove_giveaway_participant",
    CMD_CLEAR_GIVEAWAY_PARTICIPANTS: "cmd_clear_giveaway_participants",
    CMD_TEST_CHAT: "cmd_test_chat",
    CMD_SEND_CHAT: "cmd_send_chat",
    CMD_CREATE_CLIP: "cmd_create_clip",
    CMD_CREATE_STREAM_MARKER: "cmd_create_stream_marker",
    TWITCH_ACTION_RESULT: "twitch_action_result",
    WLED_RESULT: "wled_result",
    ALERT_QUEUE_UPDATE: "alert_queue_update",
    CMD_ALERT_QUEUE_PAUSE: "cmd_alert_queue_pause",
    CMD_ALERT_QUEUE_RESUME: "cmd_alert_queue_resume",
    CMD_ALERT_QUEUE_SKIP: "cmd_alert_queue_skip",
    CMD_ALERT_QUEUE_CLEAR: "cmd_alert_queue_clear",
    CMD_RESET_SESSION_STATS: "cmd_reset_session_stats",
    SESSION_STATS: "session_stats",
    CMD_TEST_SLOT: "cmd_test_slot",
    POLL_UPDATE: "poll_update",
    CMD_START_POLL: "cmd_start_poll",
    CMD_STOP_POLL: "cmd_stop_poll",
    CMD_RESET_POLL: "cmd_reset_poll",
    CMD_SET_POLL_CONFIG: "cmd_set_poll_config",
    CMD_ADD_POLL_OPTION: "cmd_add_poll_option",
    CMD_REMOVE_POLL_OPTION: "cmd_remove_poll_option",
    CMD_CLEAR_POLL_OPTIONS: "cmd_clear_poll_options",
    CMD_TEST_POLL: "cmd_test_poll",
  };

  // Пульт открывают с телефона, то есть из локальной сети: сервер требует код
  // доступа, и он уже лежит в адресе страницы (?token=…) — тот же код уходит в
  // строку подключения к шине. Без него сервер откажет в WebSocket.
  const accessCode = new URLSearchParams(location.search).get("token") || "";
  const wsUrl =
    (location.protocol === "https:" ? "wss://" : "ws://") +
    location.host +
    "/ws?role=remote" +
    (accessCode ? `&token=${encodeURIComponent(accessCode)}` : "");

  const t = (key, params) => (window.I18n ? window.I18n.t(key, params) : key);

  const statusDot = document.getElementById("statusDot");
  const statusText = document.getElementById("statusText");
  const deathValue = document.getElementById("deathValue");
  const sceneGrid = document.getElementById("sceneGrid");
  const wheelGrid = document.getElementById("wheelGrid");
  const alertGrid = document.getElementById("alertGrid");
  const themeGrid = document.getElementById("themeGrid");
  const obsCommandGrid = document.getElementById("obsCommandGrid");
  const cameraGrid = document.getElementById("cameraGrid");
  const filterGrid = document.getElementById("filterGrid");
  const remoteClipBtn = document.getElementById("remoteClipBtn");
  const remoteMarkerBtn = document.getElementById("remoteMarkerBtn");
  const chatList = document.getElementById("remoteChatList");
  const remoteChatComposer = document.getElementById("remoteChatComposer");
  const remoteChatInput = document.getElementById("remoteChatInput");
  const remoteChatSend = document.getElementById("remoteChatSend");
  const wheelCommand = document.getElementById("wheelCommand");
  const wheelElimination = document.getElementById("wheelElimination");
  const wsMusicVolume = document.getElementById("wsMusicVolume");
  const wsMusicVolumeValue = document.getElementById("wsMusicVolumeValue");
  const wsEffectsVolume = document.getElementById("wsEffectsVolume");
  const wsEffectsVolumeValue = document.getElementById("wsEffectsVolumeValue");
  const wsSpeed = document.getElementById("wsSpeed");
  const wsSpeedValue = document.getElementById("wsSpeedValue");
  const wheelParticipantsCount = document.getElementById("wheelParticipantsCount");
  const wheelParticipantsList = document.getElementById("wheelParticipantsList");
  const wheelParticipantName = document.getElementById("wheelParticipantName");
  const wheelAddParticipant = document.getElementById("wheelAddParticipant");
  const wheelClearParticipants = document.getElementById("wheelClearParticipants");
  const queueNow = document.getElementById("queueNow");
  const queuePending = document.getElementById("queuePending");
  const queuePauseState = document.getElementById("queuePauseState");
  const queueSession = document.getElementById("queueSession");
  const queueSkipBtn = document.getElementById("queueSkipBtn");
  const queuePauseBtn = document.getElementById("queuePauseBtn");
  const queueClearBtn = document.getElementById("queueClearBtn");
  const soundboardGrid = document.getElementById("soundboardGrid");
  const remotePollCommand = document.getElementById("remotePollCommand");
  const remotePollStart = document.getElementById("remotePollStart");
  const remotePollStop = document.getElementById("remotePollStop");
  const remotePollReset = document.getElementById("remotePollReset");
  const remotePollBars = document.getElementById("remotePollBars");
  const remotePollPie = document.getElementById("remotePollPie");
  const remotePollSummary = document.getElementById("remotePollSummary");
  const remotePollTest = document.getElementById("remotePollTest");
  const remotePollOptionName = document.getElementById("remotePollOptionName");
  const remotePollAddOption = document.getElementById("remotePollAddOption");
  const remotePollOptions = document.getElementById("remotePollOptions");
  const remotePollClearOptions = document.getElementById("remotePollClearOptions");

  let ws = null;
  let reconnectTimer = null;
  let isConnected = false;
  let hasLocales = false;
  let themes = [];
  let activeThemeId = null;
  let enable3d = false;
  let activeScene = null;
  let obsCommands = [];
  let cameraAngles = [];
  let activeCameraAngle = null;
  let cameraFilters = [];
  let activeFilters = [];
  let wheelConfig = { musicVolume: 50, effectsVolume: 90 };
  let wheelSpeedConfig = { speed: 3 };
  let giveaway = { command: "!go", eliminationMode: false, participants: [], count: 0 };
  let soundboard = { enabled: false, sounds: [] };
  let poll = { active: false, command: "!poll", chartType: "bars", options: [], votes: {}, total: 0 };
  let alertQueue = null; // последний снимок очереди алертов (см. EVENT_TYPES.ALERT_QUEUE_UPDATE)
  let sessionStats = null; // счёт донатов текущего стрима (см. EVENT_TYPES.SESSION_STATS)
  let currentChannel = "";
  const pendingSends = new Map(); // clientId -> { el, text, at, confirmed }
  const ECHO_MATCH_MS = 20000;
  const SEND_COOLDOWN_MS = 1600;

  function setStatus(connected) {
    isConnected = connected;
    statusDot.classList.toggle("is-connected", connected);
    if (hasLocales) {
      // Без кода доступа сервер откажет в подключении: писать «переподключение»
      // бесконечно — значит прятать от пользователя причину.
      if (!connected && !accessCode) statusText.textContent = t("remote.noCode");
      else statusText.textContent = connected ? t("remote.connected") : t("remote.reconnecting");
    }
  }

  function vibrate() {
    if (navigator.vibrate) {
      try {
        navigator.vibrate(40);
      } catch {
        /* vibration is best-effort (secure-context / device dependent) */
      }
    }
  }

  let toastTimer = null;
  function showToast(message, isError) {
    const toast = document.getElementById("remoteToast");
    if (!toast) return;
    toast.textContent = message || "";
    toast.classList.toggle("is-error", !!isError);
    toast.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      toast.hidden = true;
    }, 3000);
  }

  function send(action, payload) {
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type: EVENT_TYPES.REMOTE_ACTION, action, payload }));
    }
  }

  function sendCommand(type, payload) {
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type, payload: payload || {} }));
    }
  }

  function setSwitch(el, on) {
    if (!el) return;
    el.classList.toggle("is-on", !!on);
    el.setAttribute("aria-checked", on ? "true" : "false");
  }

  function makeButton(label, action, payload, opts) {
    opts = opts || {};
    const btn = document.createElement("button");
    btn.className = "action-btn" + (opts.className ? " " + opts.className : "");
    btn.textContent = label;
    if (opts.title) btn.title = opts.title;
    btn.addEventListener("click", () => {
      vibrate();
      const p = typeof payload === "function" ? payload() : (payload || {});
      send(action, p);
    });
    return btn;
  }

  function renderScenes() {
    sceneGrid.innerHTML = "";
    const SCENE_CLASS = {
      main: "action-btn--main",
      start: "action-btn--start",
      end: "action-btn--end",
    };
    [
      [t("scene.startLabel"), "start"],
      [t("scene.mainLabel"), "main"],
      [t("scene.pauseLabel"), "pause"],
      [t("scene.brbLabel"), "brb"],
      [t("scene.talkLabel"), "talk"],
      [t("scene.guestsLabel"), "guests"],
      [t("scene.endLabel"), "end"],
      [t("scene.wheelLabel"), "wheel"],
      [t("scene.pollLabel"), "poll"],
    ].forEach(([label, scene]) => {
      const btn = document.createElement("button");
      btn.className = "action-btn" + (SCENE_CLASS[scene] ? " " + SCENE_CLASS[scene] : "") + (scene === activeScene ? " is-active" : "");
      btn.textContent = label;
      btn.addEventListener("click", () => {
        vibrate();
        activeScene = scene;
        renderScenes();
        send("SCENE_SET", { scene });
      });
      sceneGrid.appendChild(btn);
    });
  }

  function renderWheel() {
    wheelGrid.innerHTML = "";
    wheelGrid.appendChild(makeButton(t("remote.wheelStart"), "WHEEL_START", () => ({ command: wheelCommand.value.trim() || "!go" })));
    wheelGrid.appendChild(makeButton(t("remote.wheelStop"), "WHEEL_STOP"));
    wheelGrid.appendChild(makeButton(t("remote.wheelSpin"), "WHEEL_SPIN"));
    wheelGrid.appendChild(makeButton(t("remote.wheelGenerate"), "WHEEL_GENERATE"));
    wheelGrid.appendChild(makeButton(t("remote.wheelResetParticipants"), "WHEEL_RESET_PARTICIPANTS", {}, { className: "action-btn--danger" }));
    wheelGrid.appendChild(makeButton(t("remote.wheelClearResult"), "WHEEL_CLEAR_RESULT"));
  }

  function renderWheelSettings() {
    if (wheelCommand && document.activeElement !== wheelCommand) {
      wheelCommand.value = giveaway.command || "!go";
    }
    setSwitch(wheelElimination, !!giveaway.eliminationMode);
    wsMusicVolume.value = wheelConfig.musicVolume ?? 50;
    wsMusicVolumeValue.textContent = `${wheelConfig.musicVolume ?? 50}%`;
    wsEffectsVolume.value = wheelConfig.effectsVolume ?? 90;
    wsEffectsVolumeValue.textContent = `${wheelConfig.effectsVolume ?? 90}%`;
    wsSpeed.value = wheelSpeedConfig.speed ?? 3;
    wsSpeedValue.textContent = `${wheelSpeedConfig.speed ?? 3}`;
  }

  function wireWheelSettings() {
    wheelCommand.addEventListener("change", () => {
      giveaway.command = wheelCommand.value.trim() || "!go";
    });

    wheelElimination.addEventListener("click", () => {
      const on = !giveaway.eliminationMode;
      giveaway.eliminationMode = on;
      setSwitch(wheelElimination, on);
      sendCommand(EVENT_TYPES.CMD_SET_GIVEAWAY_ELIMINATION, { enabled: on });
    });

    wsMusicVolume.addEventListener("input", () => {
      const v = Number(wsMusicVolume.value);
      wheelConfig.musicVolume = v;
      wsMusicVolumeValue.textContent = `${v}%`;
      sendCommand(EVENT_TYPES.CMD_SET_WHEEL_CONFIG, { config: wheelConfig });
    });

    wsEffectsVolume.addEventListener("input", () => {
      const v = Number(wsEffectsVolume.value);
      wheelConfig.effectsVolume = v;
      wsEffectsVolumeValue.textContent = `${v}%`;
      sendCommand(EVENT_TYPES.CMD_SET_WHEEL_CONFIG, { config: wheelConfig });
    });

    wsSpeed.addEventListener("input", () => {
      const v = Number(wsSpeed.value);
      wheelSpeedConfig.speed = v;
      wsSpeedValue.textContent = `${v}`;
      sendCommand(EVENT_TYPES.CMD_SET_WHEEL_SPEED_CONFIG, { config: { speed: v } });
    });
  }

  function renderParticipants() {
    if (!wheelParticipantsList) return;
    const participants = giveaway.participants || [];
    if (wheelParticipantsCount) {
      wheelParticipantsCount.textContent = `${t("giveaway.participants")}: ${participants.length}`;
    }
    if (!participants.length) {
      wheelParticipantsList.innerHTML = `<div class="remote-participants__empty">${t("giveaway.noParticipants")}</div>`;
      return;
    }
    wheelParticipantsList.innerHTML = participants
      .map((name) => `<div class="remote-participants__row"><span class="remote-participants__name">${escapeHtml(name)}</span><button class="remote-participants__remove" type="button" data-remove-name="${escapeHtml(name)}" title="${escapeHtml(t("giveaway.removeParticipant"))}">✕</button></div>`)
      .join("");
  }

  function wireParticipants() {
    if (!wheelAddParticipant || !wheelParticipantName) return;
    const add = () => {
      const name = (wheelParticipantName.value || "").trim();
      if (!name) return;
      sendCommand(EVENT_TYPES.CMD_ADD_GIVEAWAY_PARTICIPANT, { username: name });
      wheelParticipantName.value = "";
    };
    wheelAddParticipant.addEventListener("click", add);
    wheelParticipantName.addEventListener("keydown", (e) => {
      if (e.key === "Enter") add();
    });
    if (wheelClearParticipants) {
      wheelClearParticipants.addEventListener("click", () => {
        if (confirm(t("giveaway.clearParticipantsConfirm"))) {
          sendCommand(EVENT_TYPES.CMD_CLEAR_GIVEAWAY_PARTICIPANTS, {});
        }
      });
    }
    if (wheelParticipantsList) {
      wheelParticipantsList.addEventListener("click", (e) => {
        const btn = e.target.closest("[data-remove-name]");
        if (!btn) return;
        sendCommand(EVENT_TYPES.CMD_REMOVE_GIVEAWAY_PARTICIPANT, { username: btn.dataset.removeName });
      });
    }
  }

  function renderAlerts() {
    alertGrid.innerHTML = "";
    alertGrid.appendChild(makeButton(t("alert.follow"), "TEST_ALERT", { kind: "follow" }));
    alertGrid.appendChild(makeButton(t("alert.sub"), "TEST_ALERT", { kind: "sub" }));
    alertGrid.appendChild(makeButton(t("alert.donation"), "TEST_ALERT", { kind: "donation" }));
    alertGrid.appendChild(makeButton(t("alert.raid"), "TEST_ALERT", { kind: "raid" }));
    alertGrid.appendChild(makeButton(t("alert.hypeTrain"), "TEST_ALERT", { kind: "hype_train" }));

    // Test chat: sends a raw command (not a REMOTE_ACTION) to emit chat messages.
    const chatBtn = document.createElement("button");
    chatBtn.className = "action-btn";
    chatBtn.textContent = t("editor.testChat");
    chatBtn.addEventListener("click", () => {
      vibrate();
      sendCommand(EVENT_TYPES.CMD_TEST_CHAT, { count: 6 });
    });
    alertGrid.appendChild(chatBtn);
  }

  // Звуки шумотеки: список берётся из настроек в снимке состояния.
  function renderSoundboard() {
    if (!soundboardGrid) return;
    soundboardGrid.innerHTML = "";
    const sounds = Array.isArray(soundboard && soundboard.sounds) ? soundboard.sounds : [];
    if (!sounds.length) {
      const empty = document.createElement("div");
      empty.className = "grid-empty";
      empty.textContent = t("remote.noSounds");
      soundboardGrid.appendChild(empty);
      return;
    }
    sounds.forEach((sound) => {
      const label =
        sound.title ||
        sound.rewardTitle ||
        (sound.audioFile ? String(sound.audioFile).split("/").pop() : "") ||
        sound.id;
      soundboardGrid.appendChild(
        makeButton(label, "SOUNDBOARD_TRIGGER", () => ({
          soundId: sound.id,
          user: t("remote.soundboardUser"),
        }))
      );
    });
  }

  // Голосование: настройки и счётчики те же, что в панели «Голосование».
  function renderPoll() {
    if (!remotePollOptions) return;
    if (remotePollCommand && document.activeElement !== remotePollCommand) {
      remotePollCommand.value = poll.command || "!poll";
    }
    if (remotePollSummary) {
      const total = Number(poll.total) || 0;
      remotePollSummary.textContent = `${poll.active ? t("poll.live") : t("poll.waiting")} · ${t("poll.total", { count: total })}`;
    }
    if (remotePollStart) remotePollStart.classList.toggle("is-active", !!poll.active);
    if (remotePollBars) remotePollBars.classList.toggle("is-active", poll.chartType !== "pie");
    if (remotePollPie) remotePollPie.classList.toggle("is-active", poll.chartType === "pie");

    const options = Array.isArray(poll.options) ? poll.options : [];
    const votes = poll.votes || {};
    remotePollOptions.innerHTML = options.length
      ? options
          .map((option, index) => {
            const count = Number(votes[option.id]) || 0;
            const tally = poll.active || count > 0 ? ` — ${count}` : "";
            return `<div class="remote-participants__row">
              <span class="remote-participants__name">${index + 1}. ${escapeHtml(option.label || option.id)}${tally}</span>
              <button class="remote-participants__remove" type="button" data-remove-id="${escapeHtml(option.id)}" title="${escapeHtml(t("poll.removeOption"))}">✕</button>
            </div>`;
          })
          .join("")
      : `<div class="remote-participants__empty">${escapeHtml(t("poll.noOptions"))}</div>`;
  }

  function wirePoll() {
    const sendPollConfig = (patch) => sendCommand(EVENT_TYPES.CMD_SET_POLL_CONFIG, { config: patch });
    if (remotePollCommand) {
      remotePollCommand.addEventListener("change", () => {
        sendPollConfig({ command: remotePollCommand.value.trim() || "!poll" });
      });
    }
    const start = () => {
      vibrate();
      const command = remotePollCommand ? remotePollCommand.value.trim() || "!poll" : "!poll";
      sendCommand(EVENT_TYPES.CMD_START_POLL, { command });
    };
    if (remotePollStart) remotePollStart.addEventListener("click", start);
    if (remotePollStop) {
      remotePollStop.addEventListener("click", () => {
        vibrate();
        sendCommand(EVENT_TYPES.CMD_STOP_POLL, {});
      });
    }
    if (remotePollReset) {
      remotePollReset.addEventListener("click", () => {
        vibrate();
        sendCommand(EVENT_TYPES.CMD_RESET_POLL, {});
      });
    }
    if (remotePollBars) {
      remotePollBars.addEventListener("click", () => {
        vibrate();
        sendPollConfig({ chartType: "bars" });
      });
    }
    if (remotePollPie) {
      remotePollPie.addEventListener("click", () => {
        vibrate();
        sendPollConfig({ chartType: "pie" });
      });
    }
    if (remotePollTest) {
      remotePollTest.addEventListener("click", () => {
        vibrate();
        sendCommand(EVENT_TYPES.CMD_TEST_POLL, {});
      });
    }
    const addOption = () => {
      const label = remotePollOptionName ? remotePollOptionName.value.trim() : "";
      if (!label) {
        if (remotePollOptionName) remotePollOptionName.focus();
        return;
      }
      vibrate();
      sendCommand(EVENT_TYPES.CMD_ADD_POLL_OPTION, { label });
      remotePollOptionName.value = "";
    };
    if (remotePollAddOption) remotePollAddOption.addEventListener("click", addOption);
    if (remotePollOptionName) {
      remotePollOptionName.addEventListener("keydown", (e) => {
        if (e.key === "Enter") addOption();
      });
    }
    if (remotePollOptions) {
      remotePollOptions.addEventListener("click", (e) => {
        const btn = e.target.closest("[data-remove-id]");
        if (!btn) return;
        vibrate();
        sendCommand(EVENT_TYPES.CMD_REMOVE_POLL_OPTION, { id: btn.dataset.removeId });
      });
    }
    if (remotePollClearOptions) {
      remotePollClearOptions.addEventListener("click", () => {
        if (confirm(t("poll.clearOptionsConfirm"))) {
          vibrate();
          sendCommand(EVENT_TYPES.CMD_CLEAR_POLL_OPTIONS, {});
        }
      });
    }
  }

  /*
    Очередь алертов.

    Снимок ({ now, items, paused, pausedUntil, pending, … }) приходит и при
    подключении (поле alertQueue в STATE), и отдельным событием на каждое
    изменение, поэтому рисуем из одного места — иначе подписи и кнопки разъедутся.
  */
  function queueIsPaused() {
    const q = alertQueue;
    if (!q || !q.paused) return false;
    const until = Number(q.pausedUntil) || 0;
    // Пауза со сроком истекает сама (та же проверка в server/alert-queue.js):
    // без неё подпись «пауза до 12:30» висела бы на экране после 12:30.
    return !(until > 0 && until <= Date.now());
  }

  function formatQueueClock(ts) {
    const date = new Date(ts);
    return `${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`;
  }

  function alertNowSummary(item) {
    const parts = [];
    const amount = Number(item.amount);
    if (Number.isFinite(amount) && amount > 0) {
      parts.push(escapeHtml(`${amount}${item.currency ? ` ${item.currency}` : ""}`));
    }
    const message = String(item.message || "").trim();
    if (message) parts.push(escapeHtml(message.length > 80 ? `${message.slice(0, 79)}…` : message));
    const count = Number(item.count) || 0;
    if (count > 1) parts.push(`×${count}`);
    return parts.join(" · ");
  }

  function renderQueue() {
    if (!queueNow || !hasLocales) return;
    const q = alertQueue || { now: null, pending: 0, paused: false, pausedUntil: null };
    const now = q.now;

    if (now) {
      const summary = alertNowSummary(now);
      queueNow.innerHTML =
        `<span class="queue-panel__now-label">${escapeHtml(t("queue.now"))}</span>` +
        `<span class="queue-panel__now-user">${escapeHtml(now.user || "")}</span>` +
        (summary ? `<span class="queue-panel__now-detail">${summary}</span>` : "");
    } else {
      queueNow.innerHTML = `<span class="queue-panel__now-empty">${escapeHtml(t("queue.nothingPlaying"))}</span>`;
    }

    const pending = Number(q.pending) || 0;
    if (queuePending) {
      queuePending.textContent = pending > 0 ? t("queue.pending", { count: pending }) : t("queue.empty");
    }

    const paused = queueIsPaused();
    const pausedUntil = paused ? Number(q.pausedUntil) || 0 : 0;
    if (queuePauseState) {
      queuePauseState.hidden = !paused;
      queuePauseState.textContent = paused
        ? pausedUntil > 0
          ? t("queue.pausedUntil", { time: formatQueueClock(pausedUntil) })
          : t("queue.paused")
        : "";
      queuePauseState.classList.toggle("is-timed", pausedUntil > 0);
    }

    if (queuePauseBtn) {
      queuePauseBtn.textContent = t(paused ? "queue.resume" : "queue.pause");
      queuePauseBtn.classList.toggle("is-active", paused);
    }

    renderSessionStats();

    // Пропускать нечего, когда ничего не играет; очищать — когда очередь пуста.
    // До первого снимка кнопки не гасим: пустой блок не должен выглядеть сломанным.
    if (queueSkipBtn) queueSkipBtn.disabled = !!alertQueue && !now;
    if (queueClearBtn) queueClearBtn.disabled = !!alertQueue && pending === 0;
  }

  /*
    Счёт донатов текущего стрима.

    Считает его сервер (state.addDonationToSession) и присылает готовым: при
    подключении — в снимке состояния, дальше — событием session_stats. Пульту
    он нужен без разворачивания телефона: «сколько уже собралось» — вопрос,
    который стример задаёт себе в эфире.
  */
  function renderSessionStats() {
    if (!queueSession) return;
    const count = Number(sessionStats && sessionStats.count) || 0;
    const amount = Number(sessionStats && sessionStats.amount) || 0;
    // На пульте строка появляется с первым донатом: постоянно висящий «0» на
    // телефоне стримера, который вообще не собирает донаты, — это шум.
    if (!sessionStats || (count === 0 && amount === 0)) {
      queueSession.hidden = true;
      return;
    }
    // Формат суммы — как в строке «в эфире» выше (alertNowSummary): число и код
    // валюты. Пульт намеренно не тянет за собой таблицу символов. Итог ведётся
    // в рублях; что не удалось пересчитать, идёт отдельной строкой.
    const baseAmount = Number(sessionStats.amount) || 0;
    const baseCurrency = sessionStats.currency || "RUB";
    const extra = (Array.isArray(sessionStats.unconverted) ? sessionStats.unconverted : [])
      .map((item) => ({ amount: Number(item && item.amount) || 0, currency: (item && item.currency) || "" }))
      .filter((item) => item.amount > 0);
    const parts = [];
    if (baseAmount > 0 || !extra.length) {
      parts.push(`${baseAmount}${baseCurrency ? ` ${baseCurrency}` : ""}`);
    }
    for (const item of extra) {
      parts.push(`${item.amount}${item.currency ? ` ${item.currency}` : ""}`);
    }
    const text = parts.join(" + ") || "0";
    queueSession.hidden = false;
    queueSession.innerHTML =
      `<span class="queue-panel__session-count">${escapeHtml(t("session.count", { count }))}</span>` +
      `<span class="queue-panel__session-amount">${escapeHtml(t("session.amount", { amount: text }))}</span>` +
      `<button class="queue-panel__session-reset" type="button" data-session-reset>${escapeHtml(t("session.reset"))}</button>`;
  }

  function wireQueue() {
    if (queueSkipBtn) {
      queueSkipBtn.addEventListener("click", () => {
        vibrate();
        sendCommand(EVENT_TYPES.CMD_ALERT_QUEUE_SKIP, {});
      });
    }

    if (queuePauseBtn) {
      queuePauseBtn.addEventListener("click", () => {
        vibrate();
        // С телефона стример хочет остановить алерты прямо сейчас, поэтому
        // пауза ставится без срока — до нажатия «Продолжить».
        sendCommand(queueIsPaused() ? EVENT_TYPES.CMD_ALERT_QUEUE_RESUME : EVENT_TYPES.CMD_ALERT_QUEUE_PAUSE, {});
      });
    }

    if (queueClearBtn) {
      queueClearBtn.addEventListener("click", () => {
        vibrate();
        if (confirm(t("queue.clear"))) sendCommand(EVENT_TYPES.CMD_ALERT_QUEUE_CLEAR, {});
      });
    }

    // Кнопка сброса живёт внутри строки счёта, которая перерисовывается целиком,
    // — поэтому слушаем не кнопку, а стабильного родителя.
    if (queueSession) {
      queueSession.addEventListener("click", (event) => {
        const btn = event.target.closest("[data-session-reset]");
        if (!btn) return;
        vibrate();
        if (confirm(t("session.resetConfirm"))) sendCommand(EVENT_TYPES.CMD_RESET_SESSION_STATS, {});
      });
    }

    // Подпись «пауза до 12:30» должна пропасть и без события от сервера —
    // если телефон уснул и всё пропустил. Перерисовываем, только пока она видна.
    setInterval(() => {
      if (queuePauseState && !queuePauseState.hidden) renderQueue();
    }, 20000);
  }

  function themeCategoryLabel(category) {
    switch (category) {
      case "custom": return t("settings.themeCategoryCustom");
      case "nuclear": return t("settings.themeCategoryNuclear");
      case "teso": return t("settings.themeCategoryTeso");
      default: return t("settings.themeCategorySystem");
    }
  }

  function renderThemeSwatch(theme) {
    const isActive = theme.id === activeThemeId;
    const colors = Array.isArray(theme.colors) && theme.colors.length
      ? theme.colors
      : ["#888888", "#888888", "#888888"];
    const dots = colors
      .map((c) => `<span class="theme-swatch__dot" style="background:${escapeHtml(c)}"></span>`)
      .join("");

    const card = document.createElement("div");
    card.className = "theme-swatch" + (isActive ? " is-active" : "");
    card.setAttribute("role", "button");
    card.setAttribute("tabindex", "0");
    card.innerHTML = `
      <span class="theme-swatch__dots">${dots}</span>
      <span class="theme-swatch__name">${escapeHtml(theme.name)}</span>
      ${theme.has3d ? `<button class="theme-swatch__3d${isActive && enable3d ? " is-on" : ""}" type="button" data-action="3d" title="${escapeHtml(t("settings.theme3dToggleHint"))}">${escapeHtml(t("settings.theme3dToggle"))}</button>` : ""}
    `;

    card.addEventListener("click", () => {
      vibrate();
      send("THEME_SET", { themeId: theme.id });
    });

    const tgl = card.querySelector('[data-action="3d"]');
    if (tgl) {
      tgl.addEventListener("click", (e) => {
        e.stopPropagation();
        vibrate();
        send("THEME_SET", { themeId: theme.id, enable3d: !(isActive && enable3d) });
      });
    }

    return card;
  }

  function renderThemes() {
    themeGrid.innerHTML = "";
    if (!themes.length) {
      const empty = document.createElement("div");
      empty.className = "grid-empty";
      empty.textContent = t("remote.noThemes");
      themeGrid.appendChild(empty);
      return;
    }

    // Group themes by category, preserving the server-provided order.
    const groups = [];
    const byCategory = new Map();
    themes.forEach((theme) => {
      const category = theme.category || "system";
      let group = byCategory.get(category);
      if (!group) {
        group = { category, themes: [] };
        byCategory.set(category, group);
        groups.push(group);
      }
      group.themes.push(theme);
    });

    groups.forEach((group) => {
      const header = document.createElement("div");
      header.className = "remote-theme-group";
      header.textContent = themeCategoryLabel(group.category);
      themeGrid.appendChild(header);

      group.themes.forEach((theme) => themeGrid.appendChild(renderThemeSwatch(theme)));
    });
  }

  function renderObsCommands() {
    obsCommandGrid.innerHTML = "";
    if (!obsCommands.length) {
      const empty = document.createElement("div");
      empty.className = "grid-empty";
      empty.textContent = t("remote.noCommands");
      obsCommandGrid.appendChild(empty);
      return;
    }
    obsCommands.forEach((cmd) => {
      obsCommandGrid.appendChild(makeButton(cmd.label || cmd.requestType || cmd.id, "OBS_RAW_COMMAND", { id: cmd.id }));
    });
  }

  function renderCameras() {
    cameraGrid.innerHTML = "";
    if (!cameraAngles.length) {
      const empty = document.createElement("div");
      empty.className = "grid-empty";
      empty.textContent = t("remote.noCameras");
      cameraGrid.appendChild(empty);
      return;
    }
    cameraAngles.forEach((angle) => {
      const btn = makeButton(angle.label || angle.id, "CAMERA_SET", { angleId: angle.id });
      if (angle.id === activeCameraAngle) btn.classList.add("is-active");
      cameraGrid.appendChild(btn);
    });
  }

  function renderFilters() {
    filterGrid.innerHTML = "";
    if (!cameraFilters.length) {
      const empty = document.createElement("div");
      empty.className = "grid-empty";
      empty.textContent = t("remote.noFilters");
      filterGrid.appendChild(empty);
      return;
    }
    cameraFilters.forEach((filter) => {
      const btn = makeButton(filter.label || filter.id, "CAMERA_FILTER", { filterId: filter.id });
      if ((activeFilters || []).includes(filter.id)) btn.classList.add("is-active");
      filterGrid.appendChild(btn);
    });
  }

  function escapeHtml(s) {
    return String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  }

  const MAX_CHAT_ROWS = 60;

  function pushChat(msg) {
    if (!chatList) return;
    const empty = chatList.querySelector(".remote-chat__empty");
    if (empty) empty.remove();

    const row = document.createElement("div");
    row.className = "remote-chat__msg";
    const badges = (msg.badges || [])
      .slice(0, 3)
      .map((b, i) => {
        const url = msg.badgeImages && msg.badgeImages[i];
        return url
          ? `<img class="remote-chat__badge" src="${escapeHtml(url)}" alt="" title="${escapeHtml(String(b))}" style="padding:0;background:none;object-fit:contain" />`
          : `<span class="remote-chat__badge">${escapeHtml(String(b).slice(0, 1).toUpperCase())}</span>`;
      })
      .join("");
    row.innerHTML = `${badges}<span class="remote-chat__user" style="color:${escapeHtml(msg.color || "#cac4d0")}">${escapeHtml(msg.user)}</span><span class="remote-chat__colon">:</span><span class="remote-chat__text">${escapeHtml(msg.message)}</span>`;

    chatList.appendChild(row);
    while (chatList.children.length > MAX_CHAT_ROWS) chatList.removeChild(chatList.firstChild);
    chatList.scrollTop = chatList.scrollHeight;
  }

  function setOutgoingStatus(entry, statusClass, symbol) {
    if (!entry || !entry.el) return;
    entry.el.classList.remove("is-pending", "is-sent", "is-error");
    if (statusClass) entry.el.classList.add(statusClass);
    const statusEl = entry.el.querySelector(".remote-chat__status");
    if (statusEl) statusEl.textContent = symbol;
  }

  function pushOutgoing(text) {
    if (!chatList) return { el: null, text, at: Date.now(), confirmed: false };
    const empty = chatList.querySelector(".remote-chat__empty");
    if (empty) empty.remove();

    const row = document.createElement("div");
    row.className = "remote-chat__msg is-pending";
    const user = currentChannel || t("chatWindow.you");
    row.innerHTML = `<span class="remote-chat__user" style="color:#7ee0d6">${escapeHtml(user)}</span><span class="remote-chat__colon">:</span><span class="remote-chat__text">${escapeHtml(text)}</span><span class="remote-chat__status">…</span>`;
    chatList.appendChild(row);
    while (chatList.children.length > MAX_CHAT_ROWS) chatList.removeChild(chatList.firstChild);
    chatList.scrollTop = chatList.scrollHeight;
    return { el: row, text, at: Date.now(), confirmed: false };
  }

  function consumeOutgoingEcho(payload) {
    const text = String((payload && payload.message) || "").trim();
    if (!text) return false;
    const now = Date.now();
    for (const [clientId, entry] of pendingSends) {
      if (entry.text === text && now - entry.at < ECHO_MATCH_MS) {
        pendingSends.delete(clientId);
        setOutgoingStatus(entry, "is-sent", "✓");
        return true;
      }
    }
    return false;
  }

  function sendChatMessage() {
    const text = (remoteChatInput.value || "").trim();
    if (!text) return;
    remoteChatInput.value = "";

    if (!ws || ws.readyState !== WebSocket.OPEN) {
      setOutgoingStatus(pushOutgoing(text), "is-error", "!");
      return;
    }

    const clientId = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
    pendingSends.set(clientId, pushOutgoing(text));
    sendCommand(EVENT_TYPES.CMD_SEND_CHAT, { message: text, clientId });
    cooldownSend();
  }

  function cooldownSend() {
    if (!remoteChatSend) return;
    remoteChatSend.disabled = true;
    setTimeout(() => {
      if (remoteChatSend) remoteChatSend.disabled = false;
    }, SEND_COOLDOWN_MS);
  }

  function handleMessage(msg) {
    switch (msg.type) {
      case EVENT_TYPES.STATE: {
        const p = msg.payload || {};
        currentChannel = p.twitchChannel || "";
        if (p.appearance) {
          themes = p.appearance.themes || [];
          activeThemeId = p.appearance.activeThemeId || null;
          enable3d = !!p.appearance.enable3d;
          renderThemes();
        }
        if (p.obs) {
          if (Array.isArray(p.obs.customCommands)) {
            obsCommands = p.obs.customCommands;
            renderObsCommands();
          }
          if (Array.isArray(p.obs.cameraAngles)) {
            cameraAngles = p.obs.cameraAngles;
            renderCameras();
          }
          if (Array.isArray(p.obs.cameraFilters)) {
            cameraFilters = p.obs.cameraFilters;
            renderFilters();
          }
        }
        if (typeof p.activeCameraAngle !== "undefined") {
          activeCameraAngle = p.activeCameraAngle || null;
          renderCameras();
        }
        if (Array.isArray(p.activeFilters)) {
          activeFilters = p.activeFilters;
          renderFilters();
        }
        if (typeof p.deathCount === "number") deathValue.textContent = String(p.deathCount);
        if (p.alertQueue) {
          alertQueue = p.alertQueue;
          renderQueue();
        }
        // Счёт стрима приходит в том же снимке: иначе только что открытый
        // на телефоне пульт показывал бы пустую строку до первого доната.
        if (p.sessionDonations) {
          sessionStats = p.sessionDonations;
          renderQueue();
        }
        if (typeof p.activeScene === "string") {
          activeScene = p.activeScene;
          renderScenes();
        }
        if (p.giveaway) {
          giveaway = {
            command: p.giveaway.command || giveaway.command || "!go",
            eliminationMode: !!p.giveaway.eliminationMode,
            participants: Array.isArray(p.giveaway.participants) ? p.giveaway.participants : (giveaway.participants || []),
            count: typeof p.giveaway.count === "number" ? p.giveaway.count : (Array.isArray(p.giveaway.participants) ? p.giveaway.participants.length : (giveaway.count || 0)),
          };
          renderWheelSettings();
          renderParticipants();
        }
        if (p.soundboard) {
          soundboard = p.soundboard;
          renderSoundboard();
        }
        if (p.poll) {
          poll = p.poll;
          renderPoll();
        }
        break;
      }
      case EVENT_TYPES.THEME_UPDATE: {
        const p = msg.payload || {};
        if (p.themes) themes = p.themes;
        activeThemeId = p.activeThemeId || null;
        enable3d = !!p.enable3d;
        renderThemes();
        break;
      }
      case EVENT_TYPES.SESSION_STATS: {
        // Счёт стрима приходит готовым от сервера — пульт его только показывает.
        sessionStats = msg.payload || null;
        renderQueue();
        break;
      }
      case EVENT_TYPES.POLL_UPDATE: {
        const next = msg.payload && msg.payload.poll;
        if (next) {
          poll = next;
          renderPoll();
        }
        break;
      }
      case EVENT_TYPES.ALERT_QUEUE_UPDATE: {
        const queue = msg.payload && msg.payload.queue;
        if (queue) {
          alertQueue = queue;
          renderQueue();
        }
        break;
      }
      case EVENT_TYPES.DEATH_COUNT_UPDATE: {
        const p = msg.payload || {};
        if (typeof p.count === "number") deathValue.textContent = String(p.count);
        break;
      }
      case EVENT_TYPES.CHAT_MESSAGE: {
        const payload = msg.payload || {};
        if (!consumeOutgoingEcho(payload)) pushChat(payload);
        break;
      }
      case EVENT_TYPES.CHAT_SENT: {
        const p = msg.payload || {};
        const entry = p.clientId ? pendingSends.get(p.clientId) : null;
        if (!entry) break;
        if (p.ok) {
          entry.confirmed = true;
          setOutgoingStatus(entry, "is-sent", "✓");
        } else {
          pendingSends.delete(p.clientId);
          setOutgoingStatus(entry, "is-error", "!");
        }
        break;
      }
      case EVENT_TYPES.CAMERA_ANGLE_UPDATE: {
        activeCameraAngle = (msg.payload && msg.payload.activeCameraAngle) || null;
        renderCameras();
        break;
      }
      case EVENT_TYPES.CAMERA_FILTER_UPDATE: {
        if (msg.payload && msg.payload.filterId) {
          const set = new Set(activeFilters || []);
          if (msg.payload.active) set.add(msg.payload.filterId);
          else set.delete(msg.payload.filterId);
          activeFilters = [...set];
        }
        renderFilters();
        break;
      }
      case EVENT_TYPES.GIVEAWAY_UPDATE: {
        const g = (msg.payload && msg.payload.giveaway) || {};
        giveaway.command = g.command || giveaway.command || "!go";
        giveaway.eliminationMode = !!g.eliminationMode;
        if (Array.isArray(g.participants)) giveaway.participants = g.participants;
        if (typeof g.count === "number") giveaway.count = g.count;
        else if (Array.isArray(g.participants)) giveaway.count = g.participants.length;
        renderWheelSettings();
        renderParticipants();
        break;
      }
      case EVENT_TYPES.GIVEAWAY_PARTICIPANTS: {
        const p = msg.payload || {};
        giveaway.participants = Array.isArray(p.participants) ? p.participants : [];
        giveaway.count = typeof p.count === "number" ? p.count : giveaway.participants.length;
        renderParticipants();
        break;
      }
      case EVENT_TYPES.WHEEL_CONFIG:
        wheelConfig = (msg.payload && msg.payload.config) || wheelConfig;
        renderWheelSettings();
        break;
      case EVENT_TYPES.WHEEL_SPEED_CONFIG:
        wheelSpeedConfig = (msg.payload && msg.payload.config) || wheelSpeedConfig;
        renderWheelSettings();
        break;
      case EVENT_TYPES.LOCALES: {
        if (window.I18n) {
          window.I18n.setLocales((msg.payload && msg.payload.locales) || {});
          window.I18n.setLang(msg.payload && msg.payload.lang);
          window.I18n.apply();
        }
        hasLocales = true;
        renderScenes();
        renderWheel();
        renderWheelSettings();
        renderParticipants();
        renderAlerts();
        renderQueue();
        renderThemes();
        renderObsCommands();
        renderCameras();
        renderFilters();
        renderSoundboard();
        renderPoll();
        setStatus(isConnected);
        break;
      }
      case EVENT_TYPES.REMOTE_ACTION: {
        if (msg.action === "SCENE_SET" && msg.payload && msg.payload.scene) {
          activeScene = msg.payload.scene;
          renderScenes();
        }
        break;
      }
      case EVENT_TYPES.TWITCH_ACTION_RESULT: {
        const r = msg.payload || {};
        const isClip = r.action === "clip";
        if (r.ok) {
          showToast(isClip ? t("settings.clipCreated") : t("settings.markerCreated"), false);
        } else {
          const friendly =
            r.error === "not_configured" || r.error === "auth"
              ? t("settings.twitchActionDenied")
              : String(r.error || "");
          showToast(t(isClip ? "settings.clipFailed" : "settings.markerFailed", { error: friendly }), true);
        }
        break;
      }
      case EVENT_TYPES.WLED_RESULT: {
        const r = msg.payload || {};
        if (r.ok) {
          const done =
            r.action === "power"
              ? t(r.on ? "remote.wledOnDone" : "remote.wledOffDone")
              : t("remote.wledTestDone");
          showToast(done, false);
        } else {
          const key =
            r.error === "disabled"
              ? "settings.wledErrorDisabled"
              : r.error === "no host"
                ? "settings.wledErrorHost"
                : r.error === "no strip"
                  ? "settings.wledErrorStrip"
                  : r.error === "no matrix"
                    ? "settings.wledErrorMatrix"
                    : r.error === "unknown effect"
                      ? "settings.wledErrorEffect"
                      : r.error === "paused"
                        ? "settings.wledErrorPaused"
                        : null;
          const friendly = key ? t(key) : String(r.error || "");
          showToast(t("settings.wledFailed", { error: friendly }), true);
        }
        break;
      }
      default:
        break;
    }
  }

  function connect() {
    setStatus(false);
    ws = new WebSocket(wsUrl);
    ws.onopen = () => setStatus(true);
    ws.onmessage = (ev) => {
      try {
        handleMessage(JSON.parse(ev.data));
      } catch {
        /* ignore malformed frame */
      }
    };
    ws.onclose = () => {
      setStatus(false);
      clearTimeout(reconnectTimer);
      reconnectTimer = setTimeout(connect, 2000);
    };
    ws.onerror = () => {
      if (ws) ws.close();
    };
  }

  // Static quick-action buttons (death counter).
  document.querySelectorAll("[data-action]").forEach((btn) => {
    btn.addEventListener("click", () => {
      vibrate();
      const payload = {};
      if (btn.dataset.target) payload.target = btn.dataset.target;
      if (btn.dataset.on !== undefined) payload.on = btn.dataset.on === "1";
      send(btn.dataset.action, payload);
    });
  });

  // Clip / stream marker (raw commands, не REMOTE_ACTION).
  if (remoteClipBtn) {
    remoteClipBtn.addEventListener("click", () => {
      vibrate();
      sendCommand(EVENT_TYPES.CMD_CREATE_CLIP, {});
    });
  }
  if (remoteMarkerBtn) {
    remoteMarkerBtn.addEventListener("click", () => {
      vibrate();
      sendCommand(EVENT_TYPES.CMD_CREATE_STREAM_MARKER, { description: "" });
    });
  }

  // Слот-машина: тестовая прокрутка в обход порога доната — тот же путь,
  // что кнопка «Прокрутить» в панели «Отладка».
  const remoteSlotSpin = document.getElementById("remoteSlotSpin");
  if (remoteSlotSpin) {
    remoteSlotSpin.addEventListener("click", () => {
      vibrate();
      sendCommand(EVENT_TYPES.CMD_TEST_SLOT, {});
    });
  }

  // Новостная лента: обычное сообщение встаёт в поток, «срочно» — отдельной
  // приоритетной полосой над лентой.
  const remoteTickerText = document.getElementById("remoteTickerText");
  const sendTickerMessage = (priority) => {
    const text = remoteTickerText ? remoteTickerText.value.trim() : "";
    if (!text) {
      if (remoteTickerText) remoteTickerText.focus();
      return;
    }
    vibrate();
    send("TICKER_MESSAGE", { text, priority });
    if (remoteTickerText) remoteTickerText.value = "";
    showToast(
      t(priority === "breaking" ? "remote.tickerBreakingSent" : "remote.tickerSent"),
      false
    );
  };
  const remoteTickerSend = document.getElementById("remoteTickerSend");
  if (remoteTickerSend) {
    remoteTickerSend.addEventListener("click", () => sendTickerMessage("normal"));
  }
  const remoteTickerBreaking = document.getElementById("remoteTickerBreaking");
  if (remoteTickerBreaking) {
    remoteTickerBreaking.addEventListener("click", () => sendTickerMessage("breaking"));
  }
  if (remoteTickerText) {
    remoteTickerText.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        sendTickerMessage("normal");
      }
    });
  }

  // Tabs: control pad, wheel, and live chat.
  const remoteMain = document.getElementById("remoteMain");
  const remoteTabs = document.getElementById("remoteTabs");
  if (remoteTabs && remoteMain) {
    remoteTabs.querySelectorAll(".remote-tab").forEach((tab) => {
      tab.addEventListener("click", () => {
        const name = tab.dataset.tab;
        remoteTabs.querySelectorAll(".remote-tab").forEach((b) => b.classList.toggle("is-active", b === tab));
        remoteMain.classList.toggle("is-chat", name === "chat");
        remoteMain.classList.toggle("is-wheel", name === "wheel");
        if (chatList) chatList.scrollTop = chatList.scrollHeight;
      });
    });
  }

  if (remoteChatComposer) {
    remoteChatComposer.addEventListener("submit", (ev) => {
      ev.preventDefault();
      vibrate();
      sendChatMessage();
    });
  }

  wireWheelSettings();
  renderWheelSettings();
  wireParticipants();
  renderParticipants();
  wireQueue();
  renderQueue();
  wirePoll();
  renderPoll();
  renderSoundboard();
  connect();
})();
