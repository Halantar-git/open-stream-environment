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
  Overlay + config state for the control panel.

  Single responsibility: own the mutable state that mirrors the server's
  `state` snapshot, and map a snapshot payload into it. It is intentionally
  a plain object — the render functions read from `state.*` and the message
  router writes through `state.applySnapshot()` / direct assignments.
*/

export function createStateManager() {
  const state = {
    layout: [],
    // Какая раскладка открыта в редакторе: `main` или id сцены. Сами массивы
    // лежат в `layouts`, а `layout` — активный из них: остальные части панели
    // читают его без изменений.
    layoutTarget: "main",
    layouts: { main: [] },
    layoutPresets: [],
    pollPresets: [],
    goal: { title: "Цель", current: 0, target: 1, currency: "RUB" },
    twitchChannel: "",
    // Базовая валюта итогов: в ней показывается сумма за стрим.
    baseCurrency: "RUB",
    twitchClientId: "",
    daClientId: "",
    youtubeClientId: "",
    youtubeVideoId: "",
    twitchEnabled: true,
    donationAlertsEnabled: true,
    donatexEnabled: true,
    donatex: { enabled: true, hasToken: false, aiAlert: true, widgets: { donation: "", ai: "", music: "" } },
    youtubeEnabled: true,
    notificationSound: true,
    notificationVolume: 0.8,
    notificationRepeats: 1,
    obsScenes: [],
    obs: { enabled: false, host: "127.0.0.1", port: 4455, password: "", sceneMap: { main: "", start: "", brb: "", talk: "", guests: "", end: "", wheel: "", video: "", poll: "" } },
    soundboard: { enabled: true, volume: 0.8, queueMode: false, sounds: [] },
    wled: { enabled: false, host: "", brightness: 80, effect: 0, matrixHost: "", matrixEffect: 0, speed: 128, intensity: 128, durationMs: 3000, effects: [], commands: [] },
    donationMedia: { enabled: true, volume: 0.8, rules: [] },
    twitchRewards: [],
    tts: { enabled: true, volume: 0.9, rate: 1, lang: "ru-RU", voice: "" },
    streamdeck: { icons: { main: "", start: "", brb: "", talk: "", guests: "", end: "", wheel: "", poll: "", pause: "" } },
    selectedId: null,
    pendingAdd: null,
    appearance: { activeThemeId: "nebula", enable3d: false, activeThemeId3d: "", active3dWidgets: [], enabled3d: {}, tokens: {}, customCss: "", themes: [] },
    editorPrefs: { gridSize: 5, snapEnabled: true, aspectRatio: "16:9", layoutLocked: false, safeZone: "off", codecPreview: false },
    // Дублирует `editorPrefs.layoutLocked` для мест, которые читают флаг без
    // вложенности; значение живёт в настройках и переживает перезапуск.
    layoutLocked: false,
    hudEditHotkey: "Control+Shift+H",
    hudDisplayId: null,
    chatHudHotkey: "Control+Shift+L",
    chatHudDisplayId: null,
    chatHud: { width: 360, height: 560, x: null, y: null, opacity: 70, fontSize: 14 },
    editingThemeId: null,
    scenes: {},
    splash: { file: "" },
    topDonation: { user: "", amount: 0, currency: "RUB" },
    stats: { followerCount: null, subscriberCount: null },
    deathCount: 0,
    activeCameraAngle: null,
    activeFilters: [],
    activeSceneId: "start",
    giveaway: { active: false, command: "!go", eliminationMode: false, winner: null, count: 0, participants: [] },
    poll: { active: false, command: "!poll", chartType: "bars", options: [], votes: {}, total: 0 },
    chatBot: {
      enabled: false,
      prefix: "!",
      commands: [],
      timers: [],
      moderation: {
        enabled: false,
        linkProtection: true,
        whitelistDomains: ["youtube.com", "youtu.be", "clips.twitch.tv", "twitch.tv", "boosty.to"],
        badWords: [],
        capsThreshold: 0.7,
        maxEmotes: 15,
        maxWarns: 3,
        warnTimeoutSec: 600,
      },
    },
    connectionStatus: {},
    wledPaused: { strip: false, matrix: false, goal: false },
    wledDevices: {
      strip: { leds: null, matrix: null },
      matrix: { leds: null, matrix: null },
      goal: { leds: null, matrix: null },
    },
    sessionDonations: null, // счёт донатов текущего стрима (для превью «Счётчика»)

    wheelConfig: { musicVolume: 50, effectsVolume: 90, x: 960, y: 540 },
    wheelSpeedConfig: { speed: 3 },
    micConfig: { sensitivity: 1.5, lineWidth: 2, color: "", opacity: 0.9, visualizer_mode: "sine", barCount: 32, barGap: 2 },
    micDevices: [],
    // Что захвачено на самом деле: при выборе «по умолчанию» это может быть
    // виртуальный вход, а не тот микрофон, который ждёт пользователь.
    micActiveDevice: null,
    cameraConfig: { deviceId: "", width: 960, fps: 12, quality: 0.6, codec: "auto", bitrateKbps: 4000, enabled: true },
    // Панель ждёт сохранённый флаг камеры, прежде чем открывать устройство:
    // иначе при выключенной камере она успела бы мигнуть на старте.
    cameraConfigReady: false,
    cameraDevices: [],
    // Фактический кадр моста: что отдаёт устройство и что уходит в эфир.
    // Живёт только в панели, серверу не нужен.
    cameraStreamInfo: null,
    // Гостевые камеры: слоты хоста, приглашения и исходящие подключения
    // (гость). Ссылки живут только в панели до перезапуска.
    guestSlots: [],
    guestInvites: {},
    guestPending: {},
    // Список связей собирает сервер; в сетке их несколько, и слот их не
    // различает — только `link`.
    guestOutgoing: [],
    guestOutgoingLimit: 4,
    guestSignalUrl: "",
    // STUN/TURN гостевых камер; пустые поля — встроенные STUN-серверы.
    guestIce: { stunUrls: "", turnUrls: "", turnUser: "", turnPassword: "" },
    // Состояния исходящих связей по `link` и статус формы подключения.
    guestShares: {},
    guestShare: { slot: "", status: "idle", detail: "" },
    // Последний снимок конфига Longshot (Executive Hangar), если получен.
    longshot: null,
    // Сохранённые заготовки для панели «Шаблоны».
    tickerMessages: [],
    // Объявления, отправленные в ленту из панели за эту сессию.
    tickerSent: [],
    // Лента стоит на паузе — состояние хранится в настройках приложения.
    tickerPaused: false,
  };

  // Maps the server's `state` snapshot payload into this object.
  state.applySnapshot = (payload) => {
    state.layouts.main = payload.layout || [];
    for (const [id, scene] of Object.entries(payload.scenes || {})) {
      state.layouts[id] = scene && Array.isArray(scene.widgets) ? scene.widgets : [];
    }
    if (state.layoutTarget !== "main" && !state.layouts[state.layoutTarget]) {
      state.layoutTarget = "main";
    }
    state.layout = state.layouts[state.layoutTarget] || [];
    state.layoutPresets = payload.layoutPresets || [];
    state.pollPresets = payload.pollPresets || [];
    state.goal = payload.goal;
    state.twitchChannel = payload.twitchChannel;
    state.baseCurrency = payload.baseCurrency || state.baseCurrency;
    state.twitchClientId = payload.twitchClientId;
    state.daClientId = payload.donationAlertsClientId;
    state.youtubeClientId = payload.youtubeClientId;
    state.youtubeVideoId = payload.youtubeVideoId;
    state.twitchEnabled = payload.twitchEnabled !== false;
    state.donationAlertsEnabled = payload.donationAlertsEnabled !== false;
    state.donatexEnabled = payload.donatexEnabled !== false;
    state.donatex = payload.donatex || state.donatex;
    state.youtubeEnabled = payload.youtubeEnabled !== false;
    state.notificationSound = payload.notificationSound !== false;
    state.notificationVolume = typeof payload.notificationVolume === "number" ? payload.notificationVolume : state.notificationVolume;
    state.notificationRepeats = typeof payload.notificationRepeats === "number" ? payload.notificationRepeats : state.notificationRepeats;
    state.obs = payload.obs || state.obs;
    state.soundboard = payload.soundboard || state.soundboard;
    state.wled = payload.wled || state.wled;
    state.wledPaused = payload.wledPaused || state.wledPaused;
    state.donationMedia = payload.donationMedia || state.donationMedia;
    state.twitchRewards = payload.twitchRewards || state.twitchRewards;
    state.tts = payload.tts || state.tts;
    state.streamdeck = payload.streamdeck || state.streamdeck;
    state.appearance = payload.appearance || state.appearance;
    state.editorPrefs = payload.editor || state.editorPrefs;
    // Блокировка раскладки хранится в настройках редактора: после перезапуска
    // предохранитель должен быть там же, где его оставили.
    if (payload.editor) state.layoutLocked = !!payload.editor.layoutLocked;
    state.hudEditHotkey = payload.hud_edit_hotkey || state.hudEditHotkey;
    state.hudDisplayId = payload.hud_display_id != null ? payload.hud_display_id : null;
    state.chatHudHotkey = payload.chat_hud_hotkey || state.chatHudHotkey;
    state.chatHudDisplayId = payload.chat_hud_display_id != null ? payload.chat_hud_display_id : null;
    state.chatHud = payload.chatHud || state.chatHud;
    state.scenes = payload.scenes || state.scenes;
    state.splash = payload.splash || state.splash;
    state.topDonation = payload.topDonation || state.topDonation;
    state.stats = payload.stats || state.stats;
    state.deathCount = payload.deathCount ?? state.deathCount;
    state.activeCameraAngle = payload.activeCameraAngle ?? state.activeCameraAngle;
    state.activeFilters = payload.activeFilters || state.activeFilters;
    state.giveaway = payload.giveaway || state.giveaway;
    state.poll = payload.poll || state.poll;
    state.chatBot = payload.chatBot || state.chatBot;
    state.connectionStatus = payload.connectionStatus || state.connectionStatus;
    state.wledDevices = payload.wledDevices || state.wledDevices;
    state.sessionDonations = payload.sessionDonations || state.sessionDonations;
    state.longshot = payload.longshot || state.longshot;
    state.tickerMessages = Array.isArray(payload.tickerMessages) ? payload.tickerMessages : [];
  };

  // Переключить редактируемую раскладку, сохранив текущую в кэше.
  state.setLayoutTarget = (target) => {
    const next = target === "main" || state.layouts[target] !== undefined ? target : "main";
    state.layouts[state.layoutTarget] = state.layout;
    state.layoutTarget = next;
    state.layout = state.layouts[next] || [];
    state.selectedId = null;
    state.pendingAdd = null;
  };

  // Все раскладки сразу — для мостов камеры и микрофона: виджет может стоять
  // и на сцене, а не только на основном оверлее.
  state.allLayoutWidgets = () => Object.values(state.layouts).flat();

  return state;
}
