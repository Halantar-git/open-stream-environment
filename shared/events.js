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
  Shared vocabulary between server/index.js (Node), control/control.js and
  overlay/overlay.js (browser). Loaded as a plain <script> in the browser
  pages and via require() on the server.
*/
(function (root) {
  const EVENT_TYPES = {
    // Broadcast from server -> overlay + control
    STATE: "state", // full state snapshot, sent on connect
    LAYOUT_UPDATE: "layout_update", // full layout array, sent after any add/update/remove/reorder
    SCENE_LAYOUT_UPDATE: "scene_layout_update", // { scene, layout } — раскладка конкретной сцены
    LAYOUT_PRESETS_UPDATE: "layout_presets_update", // { presets: [{ id, name, widgetCount, createdAt, updatedAt }] }
    ALERT: "alert", // { kind: 'follow'|'sub'|'gift_sub'|'cheer'|'donation', ... }
    ALERT_QUEUE_UPDATE: "alert_queue_update", // { queue: { now, items, paused, pausedUntil, rules, stats } }
    SESSION_STATS: "session_stats", // { count, amount, currency } — счёт донатов текущего стрима
    CHAT_MESSAGE: "chat_message",
    CHAT_SENT: "chat_sent", // { clientId, ok, messageId, error? } — server -> client confirmation of an outgoing chat message
    RECENT_EVENT: "recent_event",
    REWARD_REDEEM: "reward_redeem", // { user, rewardTitle, message } — награда за баллы канала вне очереди алертов
    TICKER_MESSAGE: "ticker_message", // { text, priority: "normal"|"breaking", durationMs? } — произвольное сообщение в новостную ленту
    TICKER_PAUSE: "ticker_pause", // { paused } — лента стоит: оверлеи останавливают бегущую строку
    TICKER_CONTROL: "ticker_control", // { action: "remove"|"clear", text? } — убрать отправленное сообщение из ленты
    GOAL_UPDATE: "goal_update", // { current, target, title, currency }
    HYPE_TRAIN_UPDATE: "hype_train", // { active, ended, level, total, progress, goal, topContributions, expiresAt }
    DONATEX_AI_EVENT: "donatex_ai_event", // { characterName, aiText, aiAudio, user?, amount?, currency?, message? } — ответ ИИ-персонажа DonateX
    MUSIC_PLAY: "music_play", // { musicLink, musicTitle?, user?, silent? } — трек для виджета музыки (донат, проверка или опрос DonateX)
    MUSIC_CONTROL: "music_control", // { action: "skip" | "stop" } — управление плеером из инспектора и опроса DonateX
    OBS_SCENES_SETUP: "obs_scenes_setup", // { ok, sceneMap, createdScenes, createdSources, updatedSources, errors } — итог кнопки «Настроить сцены в OBS»
    OBS_SCENES: "obs_scenes", // { scenes } — имена сцен в подключённой OBS для подсказок в маппинге
    CONNECTION_STATUS: "connection_status", // { service, status }
    THEME_UPDATE: "theme_update", // { activeThemeId, enable3d, activeThemeId3d, tokens, themes }
    THEME_DRAFT_PREVIEW: "theme_draft_preview", // { tokens, customCss, themeId, name, clear? } — live draft for the theme preview window
    EDITOR_PREFS_UPDATE: "editor_prefs_update", // { gridSize, snapEnabled, aspectRatio, layoutLocked }
    SCENES_UPDATE: "scenes_update", // { start, brb, end }
    TOP_DONATION_UPDATE: "top_donation_update", // { user, amount, currency }
    STAT_UPDATE: "stat_update", // { followerCount, subscriberCount }
    GIVEAWAY_UPDATE: "giveaway_update", // { giveaway }
    GIVEAWAY_WHEEL: "giveaway_wheel", // { sectors }
    GIVEAWAY_SPIN: "giveaway_spin", // {}
    GIVEAWAY_PARTICIPANTS: "giveaway_participants", // { count, participants }
    POLL_UPDATE: "poll_update", // { poll }
    POLL_PRESETS_UPDATE: "poll_presets_update", // { presets: [{ id, name, ... }] }
    WHEEL_CONFIG: "wheel_config", // { config }
    WHEEL_SPEED_CONFIG: "wheel_speed_config", // { config }
    OVERLAY_MIC_CONFIG: "overlay_mic_config", // { config }
    OVERLAY_CAMERA_CONFIG: "overlay_camera_config", // { config } — глобальные настройки захвата камеры
    LONGSHOT_UPDATE: "longshot_update", // { longshot } — Executive Hangar anchor from timers.longshotrelay.com
    LOCALES: "locales", // { lang, locales: { ru, en } }
    TERMINAL_LOG: "terminal_log", // { timestamp, service, level, message, data }
    DEBUG_LOG: "debug_log", // { timestamp, service, level: "debug", message, data }
    CLEAR_TERMINAL: "clear_terminal", // server -> client: clear the log panel
    REMOTE_ACTION: "remote_action", // { action, payload } — remote quick action (command + broadcast)
    DEATH_COUNT_UPDATE: "death_count_update", // { count }
    CAMERA_ANGLE_UPDATE: "camera_angle_update", // { activeCameraAngle }
    CAMERA_FILTER_UPDATE: "camera_filter_update", // { filterId, active }
    SOUNDBOARD_PLAY: "soundboard_play",
    DONATION_MEDIA_PLAY: "donation_media_play", // { ruleId, user, amount, currency, audioFile, imageFile, videoFile, durationMs, volume } — донат-медиа // { soundId, title, user, audioFile, imageFile, videoFile }
    VIDEO_SPLASH_PLAY: "video_splash_play", // { mediaFile, scene, nextScene } — server -> overlay: play intro/brb/outro splash
    MIC_AUDIO_DATA: "mic_audio_data", // { level, wave, freq } — mic bridge (control -> server -> overlay)
    CAMERA_STREAM_CONFIG: "camera_stream_config", // { codec, width, height, fps, bitrate } — decoder config for the camera bridge
    CAMERA_DECODE_FAILED: "camera_decode_failed", // { reason } — overlay could not decode H.264; control falls back to JPEG
    CAMERA_VIDEO_FRAME: "camera_video_frame", // { blob } or { h264, keyframe, timestamp, data } — кадр камеры; событие шины, не провод
    HUD_EDIT_MODE: "hud_edit_mode", // { enabled } — game HUD overlay entered/left direct-edit mode
    HUD_HOTKEY_UPDATE: "hud_hotkey_update", // { hotkey } — current HUD toggle hotkey (after save)
    HUD_DISPLAY_UPDATE: "hud_display_update", // { displayId } — selected monitor for the HUD overlay
    CHAT_HUD_HOTKEY_UPDATE: "chat_hud_hotkey_update", // { hotkey } — current chat HUD toggle hotkey (after save)
    CHAT_HUD_DISPLAY_UPDATE: "chat_hud_display_update", // { displayId } — selected monitor for the chat HUD overlay
    CHAT_HUD_CONFIG_UPDATE: "chat_hud_config_update", // { config } — chat HUD window geometry/opacity/font (after save)
    REWARD_TTS: "reward_tts", // { text } — server -> overlay: speak a channel-point reward phrase
    TWITCH_ACTION_RESULT: "twitch_action_result", // { action, ok, message?, error? } — server -> control: clip/marker feedback
    DONATEX_QUEUE_RESULT: "donatex_queue_result", // { action: 'skipCurrent'|'skipAll'|'musicSkip', ok, skipped?, skippedCount?, error? } — итог кнопок очереди DonateX
    STREAM_INFO_RESULT: "stream_info_result", // { action: 'load'|'apply', twitch, youtube } — название/категория/теги/описание эфира; `error: 'disabled'` — сервис выключен и ничего не получал
    STREAM_CATEGORIES_RESULT: "stream_categories_result", // { service: 'twitch'|'youtube', query, ok, items: [{ id, name }] } — подсказки категорий
    WLED_RESULT: "wled_result", // { action: 'test'|'power', on?, ok, error? } — итог кнопок WLED (вспышка, вкл/выкл)
    WLED_DEVICE: "wled_device", // { leds: number|null, matrix: { w, h }|null } — что устройство сообщило в /json/info
    CHANNEL_EMOTES: "channel_emotes", // { emotes: [{ name, url }] } — родные смайлы канала; анонимному IRC они не видны
    // Гостевые камеры. Сигналинг WebRTC идёт через сервер, медиа — напрямую.
    GUEST_STATUS: "guest_status", // { slots: [{ slot, name, state, guest? }] } — server -> все локальные окна
    GUEST_INVITE: "guest_invite", // { slot, token, host, port } — server -> панель после создания приглашения
    GUEST_JOIN_REQUEST: "guest_join_request", // { slot, name? } — гость подключился, нужно подтверждение
    GUEST_ACCEPTED: "guest_accepted", // { slot } — хост пустил гостя
    GUEST_DECLINED: "guest_declined", // { slot } — хост отклонил или отозвал приглашение
    GUEST_LEFT: "guest_left", // { slot } — гость отключился
    GUEST_RECEIVER_READY: "guest_receiver_ready", // { slot } — виджет на хосте готов принять поток
    GUEST_SIGNAL: "guest_signal", // { slot, payload } — SDP/ICE в обе стороны (сервер не разбирает)

    // control -> server commands
    CMD_ADD_WIDGET: "cmd_add_widget", // { type }
    CMD_UPDATE_WIDGET: "cmd_update_widget", // { id, patch: { x?,y?,w?,h?,visible?,z?,config? } }
    CMD_REMOVE_WIDGET: "cmd_remove_widget", // { id }
    CMD_REORDER_WIDGET: "cmd_reorder_widget", // { id, direction: 'forward'|'backward' }
    CMD_SAVE_LAYOUT: "cmd_save_layout", // { layout } — persist overlay layout from HUD edit mode
    CMD_TOGGLE_HUD_EDIT_MODE: "cmd_toggle_hud_edit_mode", // {} — control panel requests HUD edit-mode toggle
    CMD_SET_HUD_HOTKEY: "cmd_set_hud_hotkey", // { hotkey } — change the global HUD toggle hotkey
    CMD_SET_HUD_DISPLAY: "cmd_set_hud_display", // { displayId } — change the monitor for the HUD overlay
    CMD_TOGGLE_CHAT_HUD: "cmd_toggle_chat_hud", // {} — control panel requests the chat HUD overlay toggle
    CMD_SET_CHAT_HUD_HOTKEY: "cmd_set_chat_hud_hotkey", // { hotkey } — change the global chat HUD toggle hotkey
    CMD_SET_CHAT_HUD_DISPLAY: "cmd_set_chat_hud_display", // { displayId } — change the monitor for the chat HUD overlay
    CMD_SET_CHAT_HUD_CONFIG: "cmd_set_chat_hud_config", // { config } — change the chat HUD window geometry/opacity/font
    CMD_SET_TWITCH_REWARDS: "cmd_set_twitch_rewards", // { rewards } — channel-point reward -> action mappings
    CMD_TEST_TWITCH_REWARD: "cmd_test_twitch_reward", // { rewardId } — simulate a channel-point redemption
    CMD_CREATE_CLIP: "cmd_create_clip", // {} — create a Twitch clip via Helix
    CMD_CREATE_STREAM_MARKER: "cmd_create_stream_marker", // { description? } — create a Twitch stream marker
    CMD_GET_STREAM_INFO: "cmd_get_stream_info", // {} — read title/category/description from Twitch and YouTube
    CMD_UPDATE_STREAM_INFO: "cmd_update_stream_info", // { title?, description?, twitchCategory?, youtubeCategory? }
    CMD_SEARCH_STREAM_CATEGORIES: "cmd_search_stream_categories", // { service: 'twitch'|'youtube', query } — подсказки категорий
    CMD_SAVE_LAYOUT_PRESET: "cmd_save_layout_preset", // { id?, name }
    CMD_APPLY_LAYOUT_PRESET: "cmd_apply_layout_preset", // { id }
    CMD_DELETE_LAYOUT_PRESET: "cmd_delete_layout_preset", // { id }
    CMD_SET_GOAL: "cmd_set_goal", // { title?, current?, target?, currency? }
    CMD_TEST_ALERT: "cmd_test_alert", // { kind }
    CMD_TEST_HYPE_TRAIN: "cmd_test_hype_train", // { action?: "next"|"end" } — тестовый поезд: состояние виджета и карточка уровня
    CMD_TICKER_MESSAGE: "cmd_ticker_message", // { text, priority? } — сообщение в новостную ленту
    CMD_TICKER_PAUSE: "cmd_ticker_pause", // { paused } — остановить или продолжить бегущую строку
    CMD_TICKER_CONTROL: "cmd_ticker_control", // { action: "remove"|"clear", text? } — убрать сообщение из ленты
    // Очередь алертов (см. server/alert-queue.js): панель и пульт могут
    // вмешаться в то, что играет и что ждёт.
    CMD_ALERT_QUEUE_PAUSE: "cmd_alert_queue_pause", // { minutes? } — без минут: до снятия вручную
    CMD_ALERT_QUEUE_RESUME: "cmd_alert_queue_resume", // {}
    CMD_ALERT_QUEUE_SKIP: "cmd_alert_queue_skip", // {} — закончить текущий и перейти к следующему
    CMD_ALERT_QUEUE_REMOVE: "cmd_alert_queue_remove", // { id }
    CMD_ALERT_QUEUE_UP: "cmd_alert_queue_up", // { id } — поднять наверх
    CMD_ALERT_QUEUE_PLAY_NOW: "cmd_alert_queue_play_now", // { id }
    CMD_ALERT_QUEUE_CLEAR: "cmd_alert_queue_clear", // {} — убрать ожидающих
    CMD_ALERT_QUEUE_CONFIG: "cmd_alert_queue_config", // { minAmount?, mergeSameUser?, mergeWindowSec? }
    CMD_RECOVER_DONATIONS: "cmd_recover_donations", // { limit? } — подтянуть с DonationAlerts пропущенные донаты
    CMD_DONATEX_SKIP_CURRENT: "cmd_donatex_skip_current", // {} — скип текущего доната очереди DonateX
    CMD_DONATEX_SKIP_ALL: "cmd_donatex_skip_all", // {} — очистить очередь донатов DonateX
    CMD_DONATEX_MUSIC_SKIP: "cmd_donatex_music_skip", // {} — пропустить трек музыкального виджета DonateX
    CMD_RESET_SESSION_STATS: "cmd_reset_session_stats", // {} — обнулить счёт донатов текущего стрима
    CMD_TEST_CHAT: "cmd_test_chat", // { message? }
    CMD_TEST_SLOT: "cmd_test_slot", // {} — тестовая прокрутка слот-машины в обход порога
    CMD_SEND_CHAT: "cmd_send_chat", // { message, clientId } — send a message to Twitch chat
    CMD_TEST_POLL: "cmd_test_poll", // {} — simulate chat votes
    CMD_SET_APP_CONFIG: "cmd_set_app_config", // { twitchChannel? }
    CMD_SET_ACTIVE_THEME: "cmd_set_active_theme", // { id, enable3d? } — select a theme and optionally toggle its 3D variant
    CMD_SET_ENABLED_3D: "cmd_set_enabled_3d", // { type, enabled } — enable/disable an individual 3D widget (фишка)
    CMD_SAVE_CUSTOM_THEME: "cmd_save_custom_theme", // { id?, name, seeds }
    CMD_DELETE_CUSTOM_THEME: "cmd_delete_custom_theme", // { id }
    CMD_DUPLICATE_CUSTOM_THEME: "cmd_duplicate_custom_theme", // { id }
    CMD_IMPORT_CUSTOM_THEME: "cmd_import_custom_theme", // { name, seeds }
    CMD_PREVIEW_THEME_DRAFT: "cmd_preview_theme_draft", // { tokens, customCss, themeId, name, clear? }
    CMD_SET_EDITOR_PREFS: "cmd_set_editor_prefs", // { gridSize?, snapEnabled?, aspectRatio?, layoutLocked? }
    CMD_SET_SCENE_CONFIG: "cmd_set_scene_config", // { sceneId, patch }
    CMD_SET_SPLASH_CONFIG: "cmd_set_splash_config", // { config: { file } } — global fallback splash media
    VIDEO_SPLASH_ENDED: "video_splash_ended", // overlay -> server: splash video finished/error — advance to pending scene
    VIDEO_SPLASH_READY: "video_splash_ready", // overlay -> server: (re)connected — replay pending splash if any
    CMD_RESET_TOP_DONATION: "cmd_reset_top_donation",
    CMD_START_GIVEAWAY: "cmd_start_giveaway", // { command }
    CMD_STOP_GIVEAWAY: "cmd_stop_giveaway",
    CMD_SHUFFLE_GIVEAWAY: "cmd_shuffle_giveaway",
    CMD_SET_GIVEAWAY_ELIMINATION: "cmd_set_giveaway_elimination", // { enabled }
    CMD_GENERATE_WHEEL: "cmd_generate_wheel",
    CMD_SPIN_WHEEL: "cmd_spin_wheel",
    CMD_SET_GIVEAWAY_WINNER: "cmd_set_giveaway_winner", // { username }
    CMD_ADD_GIVEAWAY_PARTICIPANT: "cmd_add_giveaway_participant", // { username }
    CMD_REMOVE_GIVEAWAY_PARTICIPANT: "cmd_remove_giveaway_participant", // { username }
    CMD_CLEAR_GIVEAWAY_PARTICIPANTS: "cmd_clear_giveaway_participants",
    CMD_SET_WHEEL_CONFIG: "cmd_set_wheel_config", // { config }
    CMD_SET_WHEEL_SPEED_CONFIG: "cmd_set_wheel_speed_config", // { config }
    CMD_START_POLL: "cmd_start_poll", // { command }
    CMD_STOP_POLL: "cmd_stop_poll",
    CMD_RESET_POLL: "cmd_reset_poll",
    CMD_SET_POLL_CONFIG: "cmd_set_poll_config", // { config }
    CMD_ADD_POLL_OPTION: "cmd_add_poll_option", // { label }
    CMD_REMOVE_POLL_OPTION: "cmd_remove_poll_option", // { id }
    CMD_CLEAR_POLL_OPTIONS: "cmd_clear_poll_options",
    CMD_SAVE_POLL_PRESET: "cmd_save_poll_preset", // { id?, name }
    CMD_APPLY_POLL_PRESET: "cmd_apply_poll_preset", // { id }
    CMD_DELETE_POLL_PRESET: "cmd_delete_poll_preset", // { id }
    CMD_SET_MIC_CONFIG: "cmd_set_mic_config", // { config }
    CMD_SET_CAMERA_CONFIG: "cmd_set_camera_config", // { config }
    CMD_CAMERA_DECODE_FAILED: "cmd_camera_decode_failed", // { reason } — overlay -> server -> control
    CMD_REFRESH_LONGSHOT: "cmd_refresh_longshot", // {} — fetch the Longshot timers config now
    CMD_SET_LANGUAGE: "cmd_set_language", // { lang }
    CMD_SET_YOUTUBE_VIDEO_ID: "cmd_set_youtube_video_id", // { videoId }
    CMD_SET_INTEGRATION_ENABLED: "cmd_set_integration_enabled", // { service, enabled }
    CMD_RESTART_INTEGRATION: "cmd_restart_integration", // { service } — переподключить сервис, не трогая настройки
    CMD_SET_NOTIFICATION_SOUND: "cmd_set_notification_sound", // { enabled }
    CMD_SET_NOTIFICATION_VOLUME: "cmd_set_notification_volume", // { volume: 0..1 }
    CMD_SET_NOTIFICATION_REPEATS: "cmd_set_notification_repeats", // { repeats }
    CMD_SET_OBS_CONFIG: "cmd_set_obs_config", // { host?, port?, password?, clearPassword?, sceneMap? }
    CMD_SET_SOUNDBOARD_CONFIG: "cmd_set_soundboard_config",
    CMD_SET_DONATION_MEDIA_CONFIG: "cmd_set_donation_media_config", // { config: { enabled?, volume?, rules? } }
    CMD_TEST_DONATION_MEDIA: "cmd_test_donation_media", // { ruleId } // { config }
    CMD_TEST_MUSIC: "cmd_test_music", // { url } — проверить ссылку в виджете музыки (API-команда)
    CMD_MUSIC_CONTROL: "cmd_music_control", // { action: "skip" | "stop" }
    CMD_SET_CHAT_BOT_CONFIG: "cmd_set_chat_bot_config", // { config }
    CMD_SET_TTS_CONFIG: "cmd_set_tts_config", // { config: { enabled?, volume?, rate?, lang? } }
    CMD_SET_DONATION_VOICE: "cmd_set_donation_voice", // { config: { donationAlerts?, volume? } }
    CMD_TEST_SOUNDBOARD: "cmd_test_soundboard", // { soundId }
    CMD_SET_STREAMDECK_CONFIG: "cmd_set_streamdeck_config",
    CMD_SET_WLED_CONFIG: "cmd_set_wled_config", // { config: { enabled?, host?, brightness?, effect?, durationMs? } }
    CMD_TEST_WLED: "cmd_test_wled", // {} — проверочная вспышка белым цветом
    CMD_WLED_POWER: "cmd_wled_power", // { on, target? } — вкл/выкл ленту, матрицу или обе
    CMD_SET_WLED_PAUSED: "cmd_set_wled_paused", // { target, paused } — пауза управления WLED на время веб-интерфейса
    // Гостевые камеры: приглашения, подтверждение и сигналинг.
    CMD_GUEST_INVITE: "cmd_guest_invite", // { slot, name? }
    CMD_GUEST_ACCEPT: "cmd_guest_accept", // { slot }
    CMD_GUEST_DECLINE: "cmd_guest_decline", // { slot }
    CMD_GUEST_REVOKE: "cmd_guest_revoke", // { slot }
    CMD_GUEST_JOIN: "cmd_guest_join", // { host, port, slot, token, name? }
    CMD_GUEST_LEAVE: "cmd_guest_leave", // {}
    CMD_GUEST_SUBSCRIBE: "cmd_guest_subscribe", // { slot } — какой виджет принимает поток // { config }
    CMD_GUEST_UNSUBSCRIBE: "cmd_guest_unsubscribe", // { slot } — виджет отпустил только этот слот
    CMD_RUN_OBS_COMMAND: "cmd_run_obs_command", // { id }
    CMD_SETUP_OBS_SCENES: "cmd_setup_obs_scenes", // {} — создать недостающие сцены и источники оверлея
    CMD_SET_CAMERA_ANGLE: "cmd_set_camera_angle", // { angleId }
    CMD_TRIGGER_CAMERA_FILTER: "cmd_trigger_camera_filter", // { filterId }
    EXEC_CLI_COMMAND: "exec_cli_command", // { command } — control panel CLI console
    EXEC_CLI_COMPLETION: "exec_cli_completion", // { input } — request CLI Tab completions
    CLI_COMPLETIONS: "cli_completions", // { input, completions } — server -> requesting client
    TERMINAL_FILTER: "terminal_filter", // { level } — server -> client: filter log levels
  };

  const CONNECTION_SERVICES = ["twitchChat", "twitchEvents", "donationAlerts", "donatex", "youtube", "obs", "wled"];

  const ALERT_DURATIONS_MS = {
    follow: 5000,
    sub: 6000,
    gift_sub: 6000,
    cheer: 6000,
    donation: 7000,
    boosty_sub: 6000,
    boosty_resub: 6000,
    wheel_start: 6000,
    wheel_winner: 8000,
    reward: 6000,
    ai: 7000,
    raid: 8000,
    hype_train: 6000,
  };

  const api = { EVENT_TYPES, CONNECTION_SERVICES, ALERT_DURATIONS_MS };

  if (typeof module !== "undefined" && module.exports) {
    module.exports = api;
  } else {
    root.SharedEvents = api;
  }
})(typeof window !== "undefined" ? window : globalThis);
