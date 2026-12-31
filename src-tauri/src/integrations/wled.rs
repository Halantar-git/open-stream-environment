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

//! WLED: подсветка по событиям через локальный HTTP JSON API.
//!
//! WLED — прошивка для ESP8266/ESP32 с адресуемыми лентами; устройство живёт
//! в той же локальной сети и принимает состояние на `POST /json/state`.
//! На алерт шлём цвет типа события (донорам — золотой, фолловерам — зелёный
//! и т.д.), а через заданное время возвращаем то состояние, что было до
//! вспышки. Всё общение с лентой идёт с сервера: в настройках панели адрес,
//! яркость, эффект и длительность, а в браузере WLED-трафик не нужен.
//!
//! Вспышки идут через одного работника: у WLED нет очереди, а быстрое
//! следование алертов не должно возвращать ленту к цвету предыдущей вспышки.
//! Пока OSE подключён к устройству, он забирает его под своё управление:
//! один раз запоминает исходное состояние пользователя (`Ownership`), гасит
//! устройство между вспышками и возвращает исходное состояние, когда
//! интеграцию выключают, меняют адрес или приложение закрывается.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, oneshot};

use crate::integrations::twitch_chat_control::SpawnFn;

pub const DEFAULT_BRIGHTNESS: f64 = 80.0;
pub const DEFAULT_EFFECT: f64 = 0.0;
pub const DEFAULT_SPEED: f64 = 128.0;
pub const DEFAULT_INTENSITY: f64 = 128.0;
pub const DEFAULT_DURATION_MS: f64 = 3000.0;
pub const MIN_DURATION_MS: f64 = 300.0;
pub const MAX_DURATION_MS: f64 = 30000.0;
pub const MAX_EFFECTS: usize = 30;
pub const MAX_COMMANDS: usize = 50;
pub const DEFAULT_COLOR: [u8; 3] = [255, 255, 255];
pub const DEFAULT_MATRIX_IDLE_COLOR: &str = "#9146ff";
pub const DEFAULT_MATRIX_IDLE_COLOR_RGB: [u8; 3] = [0x91, 0x46, 0xff];
pub const DEFAULT_GOAL_COLOR: &str = "#ffc107";
pub const DEFAULT_GOAL_COLOR_RGB: [u8; 3] = [255, 193, 7];
/// Номер эффекта WLED «Scrolling Text»: через него идут бегущая строка события
/// и статичный экран счётчика фолловеров.
pub const MATRIX_TEXT_EFFECT: u8 = 122;
/// Порт DDP (Distributed Display Protocol) — по нему WLED принимает готовые
/// кадры в реальном времени, минуя эффекты прошивки.
pub const DDP_PORT: u16 = 4048;
const ROLL_FRAMES: u32 = 24;
const ROLL_FRAME_MS: u64 = 33;

fn text_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string()
}

fn number_in(value: Option<&Value>, default: f64, min: f64, max: f64) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
        .unwrap_or(default)
        .clamp(min, max)
}

/// Свой эффект WLED: цвет, яркость, эффект прошивки и длительность вспышки.
/// Его запускают кнопка-сцена в настройках и команды за баллы канала.
#[derive(Clone, Debug, PartialEq)]
pub struct WledEffect {
    pub id: String,
    pub name: String,
    pub color: [u8; 3],
    pub brightness: u8,
    pub effect: u8,
    pub duration_ms: u64,
}

impl WledEffect {
    pub fn from_json(value: &Value) -> Self {
        Self {
            id: text_field(value, "id"),
            name: text_field(value, "name").chars().take(80).collect(),
            color: value
                .get("color")
                .and_then(Value::as_str)
                .and_then(color_from_hex)
                .unwrap_or(DEFAULT_COLOR),
            brightness: number_in(value.get("brightness"), DEFAULT_BRIGHTNESS, 0.0, 100.0).round()
                as u8,
            effect: number_in(value.get("effect"), DEFAULT_EFFECT, 0.0, 255.0).round() as u8,
            duration_ms: number_in(
                value.get("durationMs"),
                DEFAULT_DURATION_MS,
                MIN_DURATION_MS,
                MAX_DURATION_MS,
            )
            .round() as u64,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "color": color_to_hex(self.color),
            "brightness": self.brightness,
            "effect": self.effect,
            "durationMs": self.duration_ms,
        })
    }
}

/// Команда за баллы канала: награда Twitch → свой эффект.
#[derive(Clone, Debug, PartialEq)]
pub struct WledCommand {
    pub id: String,
    pub reward_title: String,
    pub reward_id: String,
    pub effect_id: String,
}

impl WledCommand {
    pub fn from_json(value: &Value) -> Self {
        Self {
            id: text_field(value, "id"),
            reward_title: text_field(value, "rewardTitle").chars().take(120).collect(),
            reward_id: text_field(value, "rewardId"),
            effect_id: text_field(value, "effectId"),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "rewardTitle": self.reward_title,
            "rewardId": self.reward_id,
            "effectId": self.effect_id,
        })
    }
}

/// Разобрать цвет из `#rrggbb`, `rrggbb` или `#rgb`. Неверная строка — `None`.
pub fn color_from_hex(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    let expanded = if hex.len() == 3 {
        hex.chars().flat_map(|c| [c, c]).collect::<String>()
    } else {
        hex.to_string()
    };
    if expanded.len() != 6 || !expanded.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |range: std::ops::Range<usize>| u8::from_str_radix(&expanded[range], 16).ok();
    Some([channel(0..2)?, channel(2..4)?, channel(4..6)?])
}

pub fn color_to_hex(color: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2])
}

fn color_field(value: Option<&Value>, default: [u8; 3]) -> String {
    value
        .and_then(Value::as_str)
        .and_then(color_from_hex)
        .map(color_to_hex)
        .unwrap_or_else(|| color_to_hex(default))
}

fn effects_from_json(value: Option<&Value>) -> Vec<WledEffect> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .take(MAX_EFFECTS)
                .filter(|item| item.is_object())
                .map(WledEffect::from_json)
                .collect()
        })
        .unwrap_or_default()
}

fn commands_from_json(value: Option<&Value>) -> Vec<WledCommand> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .take(MAX_COMMANDS)
                .filter(|item| item.is_object())
                .map(WledCommand::from_json)
                .collect()
        })
        .unwrap_or_default()
}

/// Найти свой эффект по id (пустой id не совпадает ни с чем).
pub fn find_effect<'a>(effects: &'a [WledEffect], id: &str) -> Option<&'a WledEffect> {
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    effects.iter().find(|effect| effect.id == id)
}

/// Найти команду по награде: id точнее названия, название сверяется без учёта
/// регистра и краевых пробелов — как у шумотеки.
pub fn match_command<'a>(
    commands: &'a [WledCommand],
    reward_id: &str,
    reward_title: &str,
) -> Option<&'a WledCommand> {
    let reward_id = reward_id.trim();
    let reward_title = reward_title.trim().to_lowercase();
    commands.iter().find(|command| {
        let id_matches = !command.reward_id.is_empty() && command.reward_id == reward_id;
        let title_matches = !command.reward_title.is_empty()
            && !reward_title.is_empty()
            && command.reward_title.to_lowercase() == reward_title;
        id_matches || title_matches
    })
}

/// Настройки интеграции из `config.wled`.
#[derive(Clone, Debug, PartialEq)]
pub struct WledConfig {
    pub enabled: bool,
    pub host: String,
    /// Яркость в процентах: WLED принимает 0..255, а человеку привычнее 0..100.
    pub brightness: u8,
    /// Номер эффекта WLED; 0 — Solid.
    pub effect: u8,
    /// Адрес отдельного устройства с матрицей: пустой — матрица не подключена,
    /// тогда вспышки идут только ленте (или одному устройству, если адрес ленты пуст).
    pub matrix_host: String,
    /// Эффект для матрицы: у неё он свой, чтобы 2D-эффект не попадал на ленту.
    pub matrix_effect: u8,
    /// Скорость и интенсивность сегмента на время вспышки (0..255): для 2D-
    /// эффектов матрицы это основные регуляторы; после вспышки возвращаются.
    pub speed: u8,
    pub intensity: u8,
    pub duration_ms: u64,
    /// Что показывает матрица в покое: `off` — обратное как было, `followers` —
    /// экран счётчика фолловеров.
    pub matrix_idle_mode: String,
    /// Цвет счётчика и бегущей строки на матрице (`#rrggbb`).
    pub matrix_idle_color: String,
    /// Раскладка змейкой у 2D-матриц WS2812B: нечётные строки идут справа налево.
    pub matrix_serpentine: bool,
    /// Показывать ли текст события на матрице вместо обычной цветовой вспышки.
    pub matrix_event_text: bool,
    /// Адрес отдельной ленты для шкалы цели доната: пустой — шкала не выводится.
    pub goal_host: String,
    /// Цвет заполнения шкалы цели доната (`#rrggbb`).
    pub goal_color: String,
    pub effects: Vec<WledEffect>,
    pub commands: Vec<WledCommand>,
}

impl WledConfig {
    pub fn from_json(value: &Value) -> Self {
        let host = value
            .get("host")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let mut effects = effects_from_json(value.get("effects"));
        // Пустой id ломает связь с командой: даём устойчивое имя по порядку.
        for (index, effect) in effects.iter_mut().enumerate() {
            if effect.id.is_empty() {
                effect.id = format!("wled_fx_{}", index + 1);
            }
        }
        let matrix_host = value
            .get("matrixHost")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        Self {
            enabled: value
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            host,
            brightness: number_in(value.get("brightness"), DEFAULT_BRIGHTNESS, 0.0, 100.0).round()
                as u8,
            effect: number_in(value.get("effect"), DEFAULT_EFFECT, 0.0, 255.0).round() as u8,
            matrix_host,
            matrix_effect: number_in(value.get("matrixEffect"), DEFAULT_EFFECT, 0.0, 255.0).round()
                as u8,
            speed: number_in(value.get("speed"), DEFAULT_SPEED, 0.0, 255.0).round() as u8,
            intensity: number_in(value.get("intensity"), DEFAULT_INTENSITY, 0.0, 255.0).round()
                as u8,
            duration_ms: number_in(
                value.get("durationMs"),
                DEFAULT_DURATION_MS,
                MIN_DURATION_MS,
                MAX_DURATION_MS,
            )
            .round() as u64,
            matrix_idle_mode: match text_field(value, "matrixIdleMode").as_str() {
                "followers" => "followers".to_string(),
                _ => "off".to_string(),
            },
            matrix_idle_color: color_field(
                value.get("matrixIdleColor"),
                DEFAULT_MATRIX_IDLE_COLOR_RGB,
            ),
            matrix_serpentine: value
                .get("matrixSerpentine")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            matrix_event_text: value
                .get("matrixEventText")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            goal_host: text_field(value, "goalHost"),
            goal_color: color_field(value.get("goalColor"), DEFAULT_GOAL_COLOR_RGB),
            effects,
            commands: commands_from_json(value.get("commands")),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "host": self.host,
            "brightness": self.brightness,
            "effect": self.effect,
            "matrixHost": self.matrix_host,
            "matrixEffect": self.matrix_effect,
            "speed": self.speed,
            "intensity": self.intensity,
            "durationMs": self.duration_ms,
            "matrixIdleMode": self.matrix_idle_mode,
            "matrixIdleColor": self.matrix_idle_color,
            "matrixSerpentine": self.matrix_serpentine,
            "matrixEventText": self.matrix_event_text,
            "goalHost": self.goal_host,
            "goalColor": self.goal_color,
            "effects": self.effects.iter().map(WledEffect::to_json).collect::<Vec<_>>(),
            "commands": self.commands.iter().map(WledCommand::to_json).collect::<Vec<_>>(),
        })
    }

    /// Настроенные устройства: лента и, если задан адрес, матрица. Вспышка
    /// уходит каждому — со своим эффектом из настроек.
    pub fn targets(&self) -> Vec<WledTarget> {
        let mut targets = Vec::new();
        if let Some(base) = base_url(&self.host) {
            targets.push(WledTarget {
                matrix: false,
                base,
                effect: self.effect,
            });
        }
        if let Some(base) = base_url(&self.matrix_host) {
            targets.push(WledTarget {
                matrix: true,
                base,
                effect: self.matrix_effect,
            });
        }
        targets
    }
}

/// Куда слать вспышку: устройство (лента или матрица), его адрес и эффект по
/// умолчанию.
#[derive(Clone, Debug, PartialEq)]
pub struct WledTarget {
    pub matrix: bool,
    pub base: String,
    pub effect: u8,
}

/// Параметры вспышки, общие для всех устройств. `effect: None` — взять эффект
/// устройства из настроек (у ленты и матрицы он свой), `Some` — эффект своего
/// пресета (он одинаков для обоих устройств).
#[derive(Clone, Copy, Debug)]
pub struct FlashStyle {
    pub color: [u8; 3],
    pub brightness: u8,
    pub speed: u8,
    pub intensity: u8,
    pub duration_ms: u64,
    pub effect: Option<u8>,
}

/// Цвет вспышки для вида события. Яркие и различимые оттенки: на ленте
/// донат от фоллоу должен отличаться с одного взгляда.
pub fn color_for_kind(kind: &str) -> [u8; 3] {
    match kind {
        "donation" | "donation_long" => [255, 193, 7],
        "follow" => [76, 175, 80],
        "sub" => [156, 39, 176],
        "gift_sub" => [233, 30, 99],
        "cheer" => [255, 152, 0],
        "raid" => [0, 188, 212],
        "hype_train" => [0, 229, 255],
        "boosty_sub" => [0, 191, 165],
        "boosty_resub" => [29, 233, 182],
        "reward" => [103, 58, 183],
        "slot_result" => [255, 215, 0],
        "wheel_start" => [120, 144, 156],
        "wheel_winner" => [255, 235, 59],
        "ai" => [124, 77, 255],
        _ => [255, 255, 255],
    }
}

/// Адрес API устройства: `192.168.1.50`, `wled.local:8080` или готовый URL.
/// Пустой или с пробелами адрес не годится — лучше не слать запрос никуда.
pub fn base_url(host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('/');
    if host.is_empty() || host.chars().any(char::is_whitespace) {
        return None;
    }
    if host.starts_with("http://") || host.starts_with("https://") {
        Some(host.to_string())
    } else {
        Some(format!("http://{host}"))
    }
}

/// Тело `POST /json/state` для вспышки: один сегмент в цвете события.
///
/// `pal: 0` — динамическая палитра «Default», собранная из `col`: без неё
/// эффекты с палитрой (особенно 2D на матрице) игнорировали бы цвет события.
/// `sx`/`ix` — скорость и интенсивность на время вспышки.
pub fn flash_payload(
    color: [u8; 3],
    brightness: u8,
    effect: u8,
    speed: u8,
    intensity: u8,
) -> Value {
    let bri = ((u32::from(brightness.min(100)) * 255 + 50) / 100) as u8;
    json!({
        "on": true,
        "bri": bri,
        "transition": 4,
        "seg": [{
            "id": 0,
            "col": [[color[0], color[1], color[2]], [color[0], color[1], color[2]], [color[0], color[1], color[2]]],
            "fx": effect,
            "pal": 0,
            "sx": speed,
            "ix": intensity,
        }],
    })
}

/// Состояние для возврата ленты: берём только записываемые поля, иначе
/// WLED может отвергнуть ответ как мусор из read-only данных.
pub fn restore_payload(state: &Value) -> Value {
    let mut out = Map::new();
    if let Some(on) = state.get("on") {
        out.insert("on".to_string(), on.clone());
    }
    if let Some(bri) = state.get("bri") {
        out.insert("bri".to_string(), bri.clone());
    }
    if let Some(segments) = state.get("seg").and_then(Value::as_array) {
        let restored: Vec<Value> = segments
            .iter()
            .map(|segment| {
                let mut map = Map::new();
                for key in [
                    "id", "col", "fx", "pal", "sx", "ix", "c1", "c2", "c3", "sel", "rev", "mi",
                    "o1", "o2", "o3", "bri",
                ] {
                    if let Some(value) = segment.get(key) {
                        map.insert(key.to_string(), value.clone());
                    }
                }
                Value::Object(map)
            })
            .collect();
        out.insert("seg".to_string(), Value::Array(restored));
    }
    out.insert("transition".to_string(), Value::from(4));
    Value::Object(out)
}

/// Тело `POST /json/state` для текста на матрице: эффект Scrolling Text
/// (`fx: 122`), текст в поле `n` сегмента — его же берёт прошивка WLED.
/// `speed: 0` останавливает бегущую строку: так число фолловеров стоит на
/// месте, пока матрица в покое.
pub fn matrix_text_payload(text: &str, color: [u8; 3], brightness: u8, speed: u8) -> Value {
    let cleaned: String = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .take(64)
        .collect();
    let bri = ((u32::from(brightness.min(100)) * 255 + 50) / 100) as u8;
    json!({
        "on": true,
        "bri": bri,
        "transition": 4,
        "seg": [{
            "id": 0,
            "col": [[color[0], color[1], color[2]], [color[0], color[1], color[2]], [color[0], color[1], color[2]]],
            "fx": MATRIX_TEXT_EFFECT,
            "sx": speed,
            "pal": 0,
            "n": cleaned,
        }],
    })
}

/// Короткий читаемый текст события для бегущей строки на матрице. Узкий экран
/// не вмещает подписи целиком, поэтому имена видов — английские и короткие.
pub fn matrix_event_text(alert: &Value) -> Option<String> {
    let kind = alert.get("kind").and_then(Value::as_str)?;
    let field = |key: &str| match alert.get(key) {
        Some(Value::String(text)) => text.trim().to_string(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(_) => String::new(),
        None => String::new(),
    };
    let raw_user = field("user");
    let user = if raw_user.is_empty() {
        "anonymous".to_string()
    } else {
        raw_user
    };
    let text = match kind {
        "follow" => format!("FOLLOW: {user}"),
        "sub" => format!("SUB: {user}"),
        "gift_sub" => {
            let count = field("count");
            if count.is_empty() {
                format!("GIFT: {user}")
            } else {
                format!("GIFT x{count}: {user}")
            }
        }
        "cheer" => {
            let amount = field("amount");
            if amount.is_empty() {
                format!("CHEER: {user}")
            } else {
                format!("CHEER x{amount}: {user}")
            }
        }
        "donation" | "donation_long" => {
            let amount = field("amount");
            if amount.is_empty() {
                format!("DONATE: {user}")
            } else {
                format!("DONATE {amount}: {user}")
            }
        }
        "raid" => {
            let viewers = field("viewers");
            if viewers.is_empty() {
                format!("RAID: {user}")
            } else {
                format!("RAID x{viewers}: {user}")
            }
        }
        "reward" => format!("REWARD: {user}"),
        "hype_train" => "HYPE TRAIN".to_string(),
        "boosty_sub" | "boosty_resub" => format!("BOOSTY: {user}"),
        "wheel_winner" | "slot_result" => format!("WIN: {user}"),
        "ai" => format!("AI: {user}"),
        _ => return None,
    };
    Some(text)
}

/// Размеры матрицы из ответа `/json/info`; у обычной ленты их нет.
pub fn matrix_dims_from_info(info: &Value) -> Option<(u32, u32)> {
    let width = info
        .pointer("/leds/matrix/w")
        .and_then(Value::as_u64)
        .filter(|value| *value > 0)?;
    let height = info
        .pointer("/leds/matrix/h")
        .and_then(Value::as_u64)
        .filter(|value| *value > 0)?;
    Some((width as u32, height as u32))
}

/// Число светодиодов ленты из ответа `/json/info`.
pub fn led_count_from_info(info: &Value) -> Option<u32> {
    info.pointer("/leds/count")
        .and_then(Value::as_u64)
        .filter(|value| *value > 0)
        .map(|value| value as u32)
}

/// Кадр шкалы цели на ленте: первые `leds * ratio` светодиодов горят цветом
/// цели (с учётом яркости), остальные погашены.
pub fn render_goal_bar(leds: u32, ratio: f32, color: [u8; 3], brightness: u8) -> Vec<u8> {
    let count = leds as usize;
    let mut buffer = vec![0u8; count * 3];
    if count == 0 {
        return buffer;
    }
    let filled = ((ratio.clamp(0.0, 1.0) * count as f32).round() as usize).min(count);
    let scale = f32::from(brightness.min(100)) / 100.0;
    let lit = [
        (f32::from(color[0]) * scale).round() as u8,
        (f32::from(color[1]) * scale).round() as u8,
        (f32::from(color[2]) * scale).round() as u8,
    ];
    for led in 0..filled {
        buffer[led * 3..led * 3 + 3].copy_from_slice(&lit);
    }
    buffer
}

/// Пиксельный шрифт 3×5 для цифр: перелистывание разрядов рисует кадры
/// напрямую по DDP, не завязываясь на пиксельные шрифты прошивки.
pub fn glyph_3x5(ch: char) -> [[bool; 3]; 5] {
    match ch {
        '0' => [
            [true, true, true],
            [true, false, true],
            [true, false, true],
            [true, false, true],
            [true, true, true],
        ],
        '1' => [
            [false, true, false],
            [true, true, false],
            [false, true, false],
            [false, true, false],
            [true, true, true],
        ],
        '2' => [
            [true, true, true],
            [false, false, true],
            [true, true, true],
            [true, false, false],
            [true, true, true],
        ],
        '3' => [
            [true, true, true],
            [false, false, true],
            [true, true, true],
            [false, false, true],
            [true, true, true],
        ],
        '4' => [
            [true, false, true],
            [true, false, true],
            [true, true, true],
            [false, false, true],
            [false, false, true],
        ],
        '5' => [
            [true, true, true],
            [true, false, false],
            [true, true, true],
            [false, false, true],
            [true, true, true],
        ],
        '6' => [
            [true, true, true],
            [true, false, false],
            [true, true, true],
            [true, false, true],
            [true, true, true],
        ],
        '7' => [
            [true, true, true],
            [false, false, true],
            [false, true, false],
            [false, true, false],
            [false, true, false],
        ],
        '8' => [
            [true, true, true],
            [true, false, true],
            [true, true, true],
            [true, false, true],
            [true, true, true],
        ],
        '9' => [
            [true, true, true],
            [true, false, true],
            [true, true, true],
            [false, false, true],
            [true, true, true],
        ],
        _ => [[false; 3]; 5],
    }
}

/// Выровнять два числа по правому краю, чтобы разряды шли друг под другом.
pub fn align_digits(previous: u64, current: u64) -> (String, String) {
    let left = previous.to_string();
    let right = current.to_string();
    let len = left.len().max(right.len());
    (format!("{left:>len$}"), format!("{right:>len$}"))
}

fn put_pixel(
    buffer: &mut [u8],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    color: [u8; 3],
    serpentine: bool,
) {
    if width == 0 || height == 0 || x < 0 || y < 0 {
        return;
    }
    let (x, y) = (x as u32, y as u32);
    if x >= width || y >= height {
        return;
    }
    // В змейке нечётные строки идут справа налево — как на лентах WS2812B.
    let column = if serpentine && y % 2 == 1 {
        width - 1 - x
    } else {
        x
    };
    let index = ((y * width + column) * 3) as usize;
    if index + 3 <= buffer.len() {
        buffer[index..index + 3].copy_from_slice(&color);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_glyph(
    buffer: &mut [u8],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    ch: char,
    color: [u8; 3],
    serpentine: bool,
    clip_top: i32,
    clip_bottom: i32,
) {
    let glyph = glyph_3x5(ch);
    for (row, bits) in glyph.iter().enumerate() {
        let py = y + row as i32;
        if py < clip_top || py >= clip_bottom {
            continue;
        }
        for (column, on) in bits.iter().enumerate() {
            if *on {
                put_pixel(
                    buffer,
                    width,
                    height,
                    x + column as i32,
                    py,
                    color,
                    serpentine,
                );
            }
        }
    }
}

/// Кадр из строки цифр (пробелы и неизвестные символы — пустые клетки).
pub fn render_digits(
    width: u32,
    height: u32,
    text: &str,
    color: [u8; 3],
    serpentine: bool,
) -> Vec<u8> {
    let mut buffer = vec![0u8; (width * height * 3) as usize];
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() || width == 0 || height == 0 {
        return buffer;
    }
    let text_width = chars.len() as i32 * 4 - 1;
    let start_x = (width as i32 - text_width) / 2;
    let glyph_y = (height as i32 - 5) / 2;
    for (index, ch) in chars.iter().enumerate() {
        draw_glyph(
            &mut buffer,
            width,
            height,
            start_x + index as i32 * 4,
            glyph_y,
            *ch,
            color,
            serpentine,
            0,
            height as i32,
        );
    }
    buffer
}

fn pad_left(text: &str, len: usize) -> Vec<char> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() >= len {
        return chars;
    }
    let mut padded = vec![' '; len - chars.len()];
    padded.extend(chars);
    padded
}

/// Кадр перелистывания: изменившиеся разряды уезжают вверх, новые въезжают
/// снизу в пределах своей клетки; на `progress = 0` кадр равен старому числу,
/// на `progress = 1` — новому.
pub fn render_rolling_frame(
    width: u32,
    height: u32,
    previous: &str,
    current: &str,
    progress: f32,
    color: [u8; 3],
    serpentine: bool,
) -> Vec<u8> {
    let progress = progress.clamp(0.0, 1.0);
    let len = previous.chars().count().max(current.chars().count());
    let prior = pad_left(previous, len);
    let next = pad_left(current, len);
    let mut buffer = vec![0u8; (width * height * 3) as usize];
    if len == 0 || width == 0 || height == 0 {
        return buffer;
    }
    let text_width = len as i32 * 4 - 1;
    let start_x = (width as i32 - text_width) / 2;
    let glyph_y = (height as i32 - 5) / 2;
    let clip_top = (glyph_y - 1).max(0);
    let clip_bottom = (glyph_y + 6).min(height as i32);
    let roll = (progress * 6.0).round() as i32;
    for index in 0..len {
        let x = start_x + index as i32 * 4;
        if prior[index] == next[index] {
            draw_glyph(
                &mut buffer,
                width,
                height,
                x,
                glyph_y,
                prior[index],
                color,
                serpentine,
                clip_top,
                clip_bottom,
            );
        } else {
            draw_glyph(
                &mut buffer,
                width,
                height,
                x,
                glyph_y - roll,
                prior[index],
                color,
                serpentine,
                clip_top,
                clip_bottom,
            );
            draw_glyph(
                &mut buffer,
                width,
                height,
                x,
                glyph_y + 6 - roll,
                next[index],
                color,
                serpentine,
                clip_top,
                clip_bottom,
            );
        }
    }
    buffer
}

/// Заголовок DDP: 10 байт (`0x41` — version 1 + push, `0x01` — RGB 8 бит,
/// id, тип данных, смещение 4 байта, длина 2 байта) и RGB-буфер строки матрицы.
pub fn ddp_packet(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let expected = (width as usize * height as usize * 3).min(pixels.len());
    let mut packet = Vec::with_capacity(10 + expected);
    packet.extend_from_slice(&[0x41, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00]);
    packet.extend_from_slice(&(expected as u16).to_be_bytes());
    packet.extend_from_slice(&pixels[..expected]);
    packet
}

/// Хост устройства из его HTTP-адреса — DDP шлётся на него же на порт 4048.
pub fn ddp_host(base: &str) -> Option<String> {
    let without_scheme = base.split("://").nth(1).unwrap_or(base);
    let host = without_scheme.split('/').next()?.split(':').next()?.trim();
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent("OpenStreamEnvironment")
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap_or_default()
    })
}

async fn fetch_state(base: &str) -> Result<Value, String> {
    let response = http_client()
        .get(format!("{base}/json/state"))
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("status {}", response.status()));
    }
    response.json().await.map_err(|error| error.to_string())
}

async fn fetch_info(base: &str) -> Result<Value, String> {
    let response = http_client()
        .get(format!("{base}/json/info"))
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("status {}", response.status()));
    }
    response.json().await.map_err(|error| error.to_string())
}

/// Что устройство сообщает о себе в `/json/info`: число светодиодов и, если
/// это матрица, её размеры (`leds.matrix`). Отсутствующие поля — `null`.
pub fn device_info_from_info(info: &Value) -> Value {
    let leds = info.pointer("/leds/count").and_then(Value::as_u64);
    let width = info
        .pointer("/leds/matrix/w")
        .and_then(Value::as_u64)
        .filter(|value| *value > 0);
    let height = info
        .pointer("/leds/matrix/h")
        .and_then(Value::as_u64)
        .filter(|value| *value > 0);
    let matrix = match (width, height) {
        (Some(w), Some(h)) => json!({ "w": w, "h": h }),
        _ => Value::Null,
    };
    json!({ "leds": leds, "matrix": matrix })
}

pub fn empty_device_info() -> Value {
    json!({ "leds": null, "matrix": null })
}

/// Сведения об обоих устройствах для снимка состояния: лента и матрица отдельно.
pub fn empty_devices_info() -> Value {
    json!({
        "strip": empty_device_info(),
        "matrix": empty_device_info(),
        "goal": empty_device_info(),
    })
}

async fn post_state(base: &str, state: &Value) -> Result<(), String> {
    let response = http_client()
        .post(format!("{base}/json/state"))
        .json(state)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("status {}", response.status()));
    }
    Ok(())
}

/// Включить или выключить ленту, не трогая цвет и эффект.
pub async fn set_power(base: &str, on: bool) -> Result<(), String> {
    post_state(base, &json!({ "on": on })).await
}

/// Запрос вспышки. `reply` нужен тестовой кнопке и пульту: по нему они
/// узнают, дошёл ли запрос до ленты.
pub struct FlashRequest {
    pub base: String,
    pub color: [u8; 3],
    pub brightness: u8,
    pub effect: u8,
    pub speed: u8,
    pub intensity: u8,
    pub duration_ms: u64,
    pub reply: Option<oneshot::Sender<Result<(), String>>>,
}

/// Куда сообщать состояние ленты: `connecting` перед проверкой, `connected`
/// после удачного запроса и `error` — после неудачного. Первый аргумент —
/// адрес устройства: ответ от старого адреса после смены настроек не должен
/// менять статус нового.
pub type StatusFn = Arc<dyn Fn(&str, &str) + Send + Sync>;

/// Куда сообщать сведения об устройстве из `/json/info`: число светодиодов и
/// размеры матрицы (или пустые поля, если устройство не опрошено).
pub type DeviceFn = Arc<dyn Fn(&str, Value) + Send + Sync>;

/// Что слать устройству в покое между вспышками: погашено или исходный вид
/// пользователя, если его включили руками с пульта или панели. Без исходного
/// состояния включённый вручную покой просто светит белым.
pub fn idle_payload(state: Option<&Value>, rest_on: bool) -> Value {
    if !rest_on {
        return json!({ "on": false });
    }
    let Some(state) = state else {
        return json!({ "on": true });
    };
    let mut payload = restore_payload(state);
    if let Value::Object(map) = &mut payload {
        map.insert("on".to_string(), Value::Bool(true));
    }
    payload
}

/// Состояние одного устройства под управлением OSE. Работник ведёт их по
/// адресу `base`, чтобы лента и матрица (и смена адреса) не затирали друг друга.
struct DeviceState {
    /// Исходное состояние `/json/state` до того, как OSE к устройству прикоснулся.
    baseline: Option<Value>,
    /// Когда вернуть устройство в покой после вспышки или бегущей строки.
    restore_at: Option<tokio::time::Instant>,
    /// Готовый кадр покоя матрицы (экран счётчика фолловеров).
    idle_state: Option<Value>,
    /// Показывать `idle_state` в покое вместо выключения/исходного вида.
    idle_mode: bool,
    /// Ручное вкл/выкл: `true` — в покое показываем исходный вид пользователя.
    rest_on: bool,
    /// Размеры матрицы из `/json/info`; без них анимация и DDP не идут.
    matrix: Option<(u32, u32)>,
    /// Число светодиодов ленты из `/json/info` для шкалы цели доната.
    leds: Option<u32>,
    /// Текущая доля шкалы цели: `(доля, цвет, яркость)`.
    goal: Option<(f32, [u8; 3], u8)>,
    /// Последнее известное число фолловеров для перелистывания разрядов.
    followers: Option<u64>,
    /// Раскладка змейкой у 2D-матриц WS2812B.
    serpentine: bool,
}

impl Default for DeviceState {
    fn default() -> Self {
        Self {
            baseline: None,
            restore_at: None,
            idle_state: None,
            idle_mode: false,
            rest_on: false,
            matrix: None,
            leds: None,
            goal: None,
            followers: None,
            serpentine: true,
        }
    }
}

/// Обновление числа фолловеров на матрице: пересчитать экран покоя и, если
/// число выросло, перелистнуть изменившиеся разряды.
pub struct MatrixFollowersRequest {
    pub base: String,
    pub count: u64,
    pub color: [u8; 3],
    pub brightness: u8,
    pub serpentine: bool,
    /// Включён ли экран счётчика (`matrixIdleMode == "followers"`).
    pub idle_mode: bool,
}

/// Бегущая строка события на матрице (тот же эффект Scrolling Text, что и у
/// экрана покоя).
pub struct MatrixTextRequest {
    pub base: String,
    pub text: String,
    pub color: [u8; 3],
    pub brightness: u8,
    pub speed: u8,
    pub duration_ms: u64,
}

/// Шкала цели доната на отдельной ленте: доля сбора рисуется по DDP.
pub struct GoalProgressRequest {
    pub base: String,
    /// Доля сбора 0..1; `None` — цель не задана, шкалу выключаем.
    pub ratio: Option<f32>,
    pub color: [u8; 3],
    pub brightness: u8,
}

/// Состояние `/json/state` до захвата и признак того, что устройство сейчас
/// смотрят по DDP (нужно снять `live` перед возвратом).
#[derive(Clone)]
struct SharedBaseline {
    state: Value,
    live: bool,
}

/// Копия исходных состояний для синхронного возврата при выходе: если рантайм
/// Tauri уже остановлен, работник не успеет дойти до восстановления.
type BaselineMap = Arc<std::sync::Mutex<HashMap<String, SharedBaseline>>>;

fn mark_baseline_live(baselines: &BaselineMap, base: &str, live: bool) {
    if let Some(snapshot) = baselines
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get_mut(base)
    {
        snapshot.live = live;
    }
}

/// Задача работнику: вспышка, ручное вкл/выкл, проверка связи или возврат
/// исходного состояния пользователю.
enum WledTask {
    Flash(FlashRequest),
    Power {
        base: String,
        on: bool,
        reply: Option<oneshot::Sender<Result<(), String>>>,
        /// Эффект, который показать при ручном включении вместо исходного.
        effect: Option<u8>,
        speed: u8,
        intensity: u8,
    },
    Probe {
        base: String,
    },
    Release {
        done: Option<std::sync::mpsc::Sender<()>>,
    },
    MatrixFollowers(MatrixFollowersRequest),
    MatrixText(MatrixTextRequest),
    GoalProgress(GoalProgressRequest),
}

/// Работник вспышек: одна очередь на все события.
#[derive(Clone)]
pub struct WledHandle {
    tx: mpsc::UnboundedSender<WledTask>,
    baselines: BaselineMap,
    /// Устройство временно отдано пользователю (открыт родной веб-интерфейс
    /// WLED): OSE возвращает ему покой и не трогает до снятия паузы.
    paused: Arc<AtomicBool>,
}

impl WledHandle {
    pub fn spawn(spawn: SpawnFn, status: StatusFn, device: DeviceFn) -> Self {
        let (tx, mut rx) = mpsc::unbounded_channel::<WledTask>();
        let baselines: BaselineMap = Arc::new(std::sync::Mutex::new(HashMap::new()));
        let worker_baselines = Arc::clone(&baselines);
        let paused = Arc::new(AtomicBool::new(false));
        let worker_paused = Arc::clone(&paused);
        (spawn)(Box::pin(async move {
            let mut devices: HashMap<String, DeviceState> = HashMap::new();

            loop {
                let next_restore = devices
                    .values()
                    .filter_map(|device| device.restore_at)
                    .min();
                let deadline = next_restore
                    .unwrap_or_else(|| tokio::time::Instant::now() + Duration::from_secs(3600));
                tokio::select! {
                    command = rx.recv() => {
                        let Some(command) = command else {
                            for base in devices.keys().cloned().collect::<Vec<_>>() {
                                release_device(&mut devices, &worker_baselines, &base).await;
                            }
                            break;
                        };
                        // На паузе устройство принадлежит пользователю (открыт его
                        // родной интерфейс WLED): обычные задачи игнорируются, кроме
                        // возврата состояния.
                        if worker_paused.load(Ordering::SeqCst)
                            && !matches!(&command, WledTask::Release { .. })
                        {
                            match command {
                                WledTask::Flash(FlashRequest { reply, .. })
                                | WledTask::Power { reply, .. } => {
                                    if let Some(reply) = reply {
                                        let _ = reply.send(Err("paused".to_string()));
                                    }
                                }
                                _ => {}
                            }
                            continue;
                        }
                        match command {
                            WledTask::Flash(request) => {
                                let base = request.base.clone();
                                let result = match ensure_baseline(&mut devices, &worker_baselines, &base).await {
                                    Ok(()) => apply_flash(&request).await,
                                    Err(error) => Err(error),
                                };
                                let ok = result.is_ok();
                                status(&base, if ok { "connected" } else { "error" });
                                if let Some(reply) = request.reply {
                                    let _ = reply.send(result);
                                }
                                if let Some(device) = devices.get_mut(&base) {
                                    if ok {
                                        device.restore_at = Some(
                                            tokio::time::Instant::now()
                                                + Duration::from_millis(request.duration_ms),
                                        );
                                    } else if device.baseline.is_some() {
                                        // Устройство всё равно под управлением OSE —
                                        // неудачная вспышка не повод оставлять чужой вид.
                                        device.restore_at = None;
                                        apply_idle(&base, device).await;
                                    }
                                }
                            }
                            WledTask::Power {
                                base,
                                on,
                                reply,
                                effect,
                                speed,
                                intensity,
                            } => {
                                // Ручное вкл/выкл — это состояние покоя: после
                                // вспышки возвращаемся к нему, а не к выключенному.
                                // При включении показываем выбранный эффект, а не
                                // только исходный вид из WLED.
                                let result = match devices.get_mut(&base) {
                                    Some(device) if device.baseline.is_some() => {
                                        device.restore_at = None;
                                        device.rest_on = on;
                                        let payload = if on && device.idle_mode {
                                            match device.idle_state.clone() {
                                                Some(idle) => idle,
                                                None => powered_payload(
                                                    device.baseline.as_ref(),
                                                    effect,
                                                    speed,
                                                    intensity,
                                                ),
                                            }
                                        } else if on {
                                            powered_payload(
                                                device.baseline.as_ref(),
                                                effect,
                                                speed,
                                                intensity,
                                            )
                                        } else {
                                            idle_payload(device.baseline.as_ref(), false)
                                        };
                                        post_state(&base, &payload).await
                                    }
                                    _ => set_power(&base, on).await,
                                };
                                status(&base, if result.is_ok() { "connected" } else { "error" });
                                if let Some(reply) = reply {
                                    let _ = reply.send(result);
                                }
                            }
                            WledTask::Probe { base } => {
                                status(&base, "connecting");
                                match fetch_info(&base).await {
                                  Ok(info) => {
                                        device(&base, device_info_from_info(&info));
                                        let dims = matrix_dims_from_info(&info);
                                        let leds = led_count_from_info(&info);
                                        // Успешная проверка — повод забрать устройство:
                                        // запоминаем исходное состояние и гасим ленту
                                        // до первой вспышки.
                                        if ensure_baseline(&mut devices, &worker_baselines, &base).await.is_ok() {
                                            let entry = devices.entry(base.clone()).or_default();
                                            if let Some((w, h)) = dims {
                                                entry.matrix = Some((w, h));
                                            }
                                            if let Some(count) = leds {
                                                entry.leds = Some(count);
                                            }
                                            if entry.goal.is_some() {
                                                let _ = draw_goal(&base, entry, &worker_baselines).await;
                                            } else {
                                                apply_idle(&base, entry).await;
                                            }
                                        }
                                        status(&base, "connected");
                                    }
                                    Err(_) => status(&base, "error"),
                                }
                            }
                            WledTask::Release { done } => {
                                for base in devices.keys().cloned().collect::<Vec<_>>() {
                                    release_device(&mut devices, &worker_baselines, &base).await;
                                }
                                if let Some(done) = done {
                                    let _ = done.send(());
                                }
                            }
                            WledTask::MatrixFollowers(request) => {
                                let base = request.base.clone();
                                let _ = ensure_baseline(&mut devices, &worker_baselines, &base).await;
                                let device = devices.entry(base.clone()).or_default();
                                device.serpentine = request.serpentine;
                                let was_idle = device.idle_mode;
                                device.idle_mode = request.idle_mode;
                                let active = device.restore_at.is_some();
                                if !request.idle_mode {
                                    let had_idle = device.idle_state.take().is_some();
                                    device.followers = None;
                                    // Экран выключали — возвращаем обычный покой;
                                    // повторный запрос без экрана ничего не шлёт.
                                    if !active && (was_idle || had_idle) {
                                        apply_idle(&base, device).await;
                                    }
                                } else {
                                    let previous = device.followers;
                                    device.followers = Some(request.count);
                                    let idle = matrix_text_payload(
                                        &request.count.to_string(),
                                        request.color,
                                        request.brightness,
                                        0,
                                    );
                                    device.idle_state = Some(idle.clone());
                                    if active {
                                        // Во время бегущей строки события не мешаем:
                                        // новое число встанет на матрицу сразу после неё.
                                    } else if let Some((width, height)) = device
                                        .matrix
                                        .filter(|(w, h)| *w > 0 && *h > 0)
                                    {
                                        let should_roll = previous
                                            .map(|prev| prev < request.count)
                                            .unwrap_or(false);
                                        if should_roll {
                                            let (from, to) = align_digits(
                                                previous.unwrap_or(request.count),
                                                request.count,
                                            );
                                            mark_baseline_live(&worker_baselines, &base, true);
                                            play_roll_animation(
                                                &base,
                                                width,
                                                height,
                                                &from,
                                                &to,
                                                request.color,
                                                request.serpentine,
                                            )
                                            .await;
                                            let _ = post_state(&base, &json!({ "live": false })).await;
                                            mark_baseline_live(&worker_baselines, &base, false);
                                            let _ = post_state(&base, &idle).await;
                                        } else {
                                            let _ = post_state(&base, &idle).await;
                                        }
                                    } else {
                                        let _ = post_state(&base, &idle).await;
                                    }
                                }
                            }
                            WledTask::MatrixText(request) => {
                                let base = request.base.clone();
                                let _ = ensure_baseline(&mut devices, &worker_baselines, &base).await;
                                let payload = matrix_text_payload(
                                    &request.text,
                                    request.color,
                                    request.brightness,
                                    request.speed,
                                );
                                let result = post_state(&base, &payload).await;
                                status(&base, if result.is_ok() { "connected" } else { "error" });
                                if result.is_ok() {
                                    let device = devices.entry(base).or_default();
                                    device.restore_at = Some(
                                        tokio::time::Instant::now()
                                            + Duration::from_millis(request.duration_ms),
                                    );
                                }
                            }
                            WledTask::GoalProgress(request) => {
                                let base = request.base.clone();
                                let _ = ensure_baseline(&mut devices, &worker_baselines, &base).await;
                                let device = devices.entry(base.clone()).or_default();
                                device.goal = request.ratio.map(|ratio| {
                                    (ratio.clamp(0.0, 1.0), request.color, request.brightness)
                                });
                                let result = draw_goal(&base, device, &worker_baselines).await;
                                if request.ratio.is_some() {
                                    status(
                                        &base,
                                        if result.is_ok() { "connected" } else { "error" },
                                    );
                                }
                            }
                        }
                    }
                    _ = tokio::time::sleep_until(deadline), if next_restore.is_some() => {
                        let now = tokio::time::Instant::now();
                        let due: Vec<String> = devices
                            .iter()
                            .filter(|(_, device)| {
                                device.restore_at.map(|at| at <= now).unwrap_or(false)
                            })
                            .map(|(base, _)| base.clone())
                            .collect();
                        for base in due {
                            if let Some(device) = devices.get_mut(&base) {
                                device.restore_at = None;
                                apply_idle(&base, device).await;
                            }
                        }
                    }
                }
            }
        }));
        Self {
            tx,
            baselines,
            paused,
        }
    }

    /// Поставить устройство на паузу или вернуть под управление OSE.
    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::SeqCst);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn flash(&self, request: FlashRequest) {
        let _ = self.tx.send(WledTask::Flash(request));
    }

    pub fn power(
        &self,
        base: String,
        on: bool,
        reply: Option<oneshot::Sender<Result<(), String>>>,
        effect: Option<u8>,
        speed: u8,
        intensity: u8,
    ) {
        let _ = self.tx.send(WledTask::Power {
            base,
            on,
            reply,
            effect,
            speed,
            intensity,
        });
    }

    /// Проверить доступность ленты и забрать её под управление OSE.
    pub fn probe(&self, base: String) {
        let _ = self.tx.send(WledTask::Probe { base });
    }

    /// Вернуть устройству исходное состояние пользователя. `done` приходит,
    /// когда запрос отработал (или устройство уже не под управлением).
    pub fn release(&self, done: Option<std::sync::mpsc::Sender<()>>) {
        let _ = self.tx.send(WledTask::Release { done });
    }

    /// Обновить число фолловеров на матрице.
    pub fn update_matrix_followers(&self, request: MatrixFollowersRequest) {
        let _ = self.tx.send(WledTask::MatrixFollowers(request));
    }

    /// Показать бегущую строку события на матрице.
    pub fn matrix_event(&self, request: MatrixTextRequest) {
        let _ = self.tx.send(WledTask::MatrixText(request));
    }

    /// Обновить шкалу цели доната на отдельной ленте.
    pub fn update_goal_progress(&self, request: GoalProgressRequest) {
        let _ = self.tx.send(WledTask::GoalProgress(request));
    }

    /// Синхронно вернуть исходное состояние всем устройствам, чьи исходные
    /// состояния ещё не восстановлены. Нужен при выходе: рантайм Tauri может
    /// остановиться раньше, чем работник дойдёт до задачи `Release`, поэтому
    /// запрос идёт напрямую через сокет с коротким таймаутом.
    pub fn restore_baselines_blocking(&self) {
        let entries: Vec<(String, SharedBaseline)> = {
            let mut guard = self
                .baselines
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            guard.drain().collect()
        };
        for (base, snapshot) in entries {
            if snapshot.live {
                let _ = post_state_blocking(
                    &base,
                    &json!({ "live": false }),
                    Duration::from_millis(600),
                );
            }
            let _ = post_state_blocking(
                &base,
                &restore_payload(&snapshot.state),
                Duration::from_millis(800),
            );
        }
    }
}

/// Что отправить при ручном включении: исходный вид пользователя, но с
/// выбранным в настройках эффектом. Если исходного состояния нет, собираем
/// минимальный сегмент с белым цветом.
pub fn powered_payload(
    state: Option<&Value>,
    effect: Option<u8>,
    speed: u8,
    intensity: u8,
) -> Value {
    let mut payload = match state {
        Some(state) => restore_payload(state),
        None => json!({ "on": true }),
    };
    let Value::Object(map) = &mut payload else {
        return json!({ "on": true });
    };
    map.insert("on".to_string(), Value::Bool(true));
    let Some(effect) = effect else {
        return payload;
    };
    let segments = map
        .entry("seg".to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    if !segments.is_array() {
        *segments = Value::Array(Vec::new());
    }
    let list = segments.as_array_mut().expect("seg is an array");
    let segment = if let Some(Value::Object(first)) = list.first_mut() {
        first
    } else {
        list.push(json!({}));
        match list.last_mut() {
            Some(Value::Object(first)) => first,
            _ => return payload,
        }
    };
    segment.insert("id".to_string(), json!(0));
    segment.insert("fx".to_string(), json!(effect));
    segment.insert("sx".to_string(), json!(speed));
    segment.insert("ix".to_string(), json!(intensity));
    segment.entry("pal".to_string()).or_insert_with(|| json!(0));
    segment
        .entry("col".to_string())
        .or_insert_with(|| json!([[255, 255, 255], [255, 255, 255], [255, 255, 255]]));
    payload
}

/// Забрать устройство: запомнить исходное состояние, если ещё не запоминали.
async fn ensure_baseline(
    devices: &mut HashMap<String, DeviceState>,
    baselines: &BaselineMap,
    base: &str,
) -> Result<(), String> {
    if devices
        .get(base)
        .map(|device| device.baseline.is_some())
        .unwrap_or(false)
    {
        return Ok(());
    }
    let state = fetch_state(base).await?;
    let entry = devices.entry(base.to_string()).or_default();
    if entry.baseline.is_none() {
        entry.baseline = Some(state.clone());
        baselines
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .entry(base.to_string())
            .or_insert(SharedBaseline { state, live: false });
    }
    Ok(())
}

/// Вернуть исходное состояние и забыть устройство.
async fn release_device(
    devices: &mut HashMap<String, DeviceState>,
    baselines: &BaselineMap,
    base: &str,
) {
    if let Some(device) = devices.remove(base) {
        if device.goal.is_some() {
            let _ = post_state(base, &json!({ "live": false })).await;
        }
        if let Some(state) = device.baseline {
            let _ = post_state(base, &restore_payload(&state)).await;
        }
        // Запись убираем только после попытки вернуть состояние: если рантайм
        // остановится посреди запроса, синхронный резерв в exit всё ещё видит baseline.
        baselines
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(base);
    }
}

/// Нарисовать шкалу цели на ленте: заполненные светодиоды — цветом цели,
/// остальные погашены. Шлётся кадром DDP в реальном времени.
async fn draw_goal(
    base: &str,
    device: &mut DeviceState,
    baselines: &BaselineMap,
) -> Result<(), String> {
    let Some((ratio, color, brightness)) = device.goal else {
        let _ = post_state(base, &json!({ "live": false })).await;
        mark_baseline_live(baselines, base, false);
        return post_state(base, &json!({ "on": false })).await;
    };
    let Some(leds) = device.leds.filter(|leds| *leds > 0) else {
        return Ok(());
    };
    let host = ddp_host(base).ok_or_else(|| "no host".to_string())?;
    let pixels = render_goal_bar(leds, ratio, color, brightness);
    let packet = ddp_packet(leds, 1, &pixels);
    let socket = tokio::net::UdpSocket::bind("0.0.0.0:0")
        .await
        .map_err(|error| error.to_string())?;
    let _ = post_state(base, &json!({ "on": true })).await;
    socket
        .send_to(&packet, (host.as_str(), DDP_PORT))
        .await
        .map_err(|error| error.to_string())?;
    mark_baseline_live(baselines, base, true);
    Ok(())
}

/// Вернуть устройство в покой: экран счётчика, исходный вид или погасить.
async fn apply_idle(base: &str, device: &mut DeviceState) {
    if device.idle_mode {
        if let Some(idle) = device.idle_state.clone() {
            let _ = post_state(base, &idle).await;
            return;
        }
    }
    let payload = idle_payload(device.baseline.as_ref(), device.rest_on);
    let _ = post_state(base, &payload).await;
}

/// Плавное (ease-out) вертикальное перелистывание изменившихся разрядов
/// по UDP: 24 кадра по 33 мс, затем пакет `live:false` шлёт вызывающий.
async fn play_roll_animation(
    base: &str,
    width: u32,
    height: u32,
    previous: &str,
    current: &str,
    color: [u8; 3],
    serpentine: bool,
) {
    let Some(host) = ddp_host(base) else {
        return;
    };
    let Ok(socket) = tokio::net::UdpSocket::bind("0.0.0.0:0").await else {
        return;
    };
    let _ = post_state(base, &json!({ "on": true })).await;
    for frame in 0..ROLL_FRAMES {
        let t = if ROLL_FRAMES > 1 {
            frame as f32 / (ROLL_FRAMES - 1) as f32
        } else {
            1.0
        };
        let eased = 1.0 - (1.0 - t).powi(3);
        let pixels =
            render_rolling_frame(width, height, previous, current, eased, color, serpentine);
        let packet = ddp_packet(width, height, &pixels);
        let _ = socket.send_to(&packet, (host.as_str(), DDP_PORT)).await;
        tokio::time::sleep(Duration::from_millis(ROLL_FRAME_MS)).await;
    }
}

async fn apply_flash(request: &FlashRequest) -> Result<(), String> {
    let payload = flash_payload(
        request.color,
        request.brightness,
        request.effect,
        request.speed,
        request.intensity,
    );
    post_state(&request.base, &payload).await
}

/// POST `/json/state` без асинхронного рантайма: используется только при
/// выходе, когда рантайм Tauri уже мог остановиться.
fn post_state_blocking(base: &str, state: &Value, timeout: Duration) -> bool {
    use std::io::{Read, Write};
    use std::net::{TcpStream, ToSocketAddrs};
    if base.starts_with("https://") {
        return false;
    }
    let Some(rest) = base.split("://").nth(1) else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().unwrap_or(80)),
        None => (authority, 80),
    };
    if host.is_empty() {
        return false;
    }
    let Ok(mut addresses) = (host, port).to_socket_addrs() else {
        return false;
    };
    let Some(address) = addresses.next() else {
        return false;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&address, timeout) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let body = state.to_string();
    let request = format!(
        "POST /json/state HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut reply = [0u8; 64];
    let read = stream.read(&mut reply).unwrap_or(0);
    let text = String::from_utf8_lossy(&reply[..read]);
    text.starts_with("HTTP/1.1 2") || text.starts_with("HTTP/1.0 2")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_is_clamped_to_sane_ranges() {
        let config = WledConfig::from_json(&json!({
            "enabled": true,
            "host": " 192.168.1.50 ",
            "brightness": 250,
            "effect": -5,
            "matrixHost": " 192.168.1.51 ",
            "matrixEffect": 126,
            "speed": 300,
            "intensity": -5,
            "durationMs": 10,
        }));
        assert!(config.enabled);
        assert_eq!(config.host, "192.168.1.50");
        assert_eq!(config.matrix_host, "192.168.1.51");
        assert_eq!(config.matrix_effect, 126);
        assert_eq!(config.brightness, 100);
        assert_eq!(config.effect, 0);
        assert_eq!(config.speed, 255);
        assert_eq!(config.intensity, 0);
        assert_eq!(config.duration_ms, MIN_DURATION_MS as u64);
    }

    #[test]
    fn a_host_gets_a_scheme_and_trailing_slash_is_removed() {
        assert_eq!(
            base_url("192.168.1.50/"),
            Some("http://192.168.1.50".to_string())
        );
        assert_eq!(
            base_url("http://wled.local:8080/"),
            Some("http://wled.local:8080".to_string())
        );
        assert_eq!(base_url("   "), None);
        assert_eq!(base_url("192.168.1.50 bad"), None);
    }

    #[test]
    fn a_flash_payload_uses_the_event_color() {
        let payload = flash_payload([255, 193, 7], 80, 3, 190, 64);
        assert_eq!(payload["on"], json!(true));
        assert_eq!(payload["bri"], json!(204));
        assert_eq!(payload["seg"][0]["id"], json!(0));
        assert_eq!(payload["seg"][0]["fx"], json!(3));
        assert_eq!(payload["seg"][0]["col"][0], json!([255, 193, 7]));
        // Палитра из цветов события и скорость/интенсивность сегмента.
        assert_eq!(payload["seg"][0]["pal"], json!(0));
        assert_eq!(payload["seg"][0]["sx"], json!(190));
        assert_eq!(payload["seg"][0]["ix"], json!(64));
    }

    #[test]
    fn powered_payload_keeps_the_users_color_but_uses_the_selected_effect() {
        let state = json!({
            "on": false,
            "bri": 120,
            "seg": [{ "id": 0, "col": [[10, 20, 30], [0, 0, 0], [0, 0, 0]], "fx": 0, "sx": 10, "ix": 20 }],
        });
        let payload = powered_payload(Some(&state), Some(9), 200, 150);
        assert_eq!(payload["on"], json!(true));
        assert_eq!(payload["bri"], json!(120));
        assert_eq!(payload["seg"][0]["fx"], json!(9));
        assert_eq!(payload["seg"][0]["sx"], json!(200));
        assert_eq!(payload["seg"][0]["ix"], json!(150));
        assert_eq!(payload["seg"][0]["col"][0], json!([10, 20, 30]));

        let bare = powered_payload(None, Some(5), 128, 128);
        assert_eq!(bare["on"], json!(true));
        assert_eq!(bare["seg"][0]["id"], json!(0));
        assert_eq!(bare["seg"][0]["fx"], json!(5));
        assert_eq!(bare["seg"][0]["pal"], json!(0));

        let no_effect = powered_payload(Some(&state), None, 128, 128);
        assert_eq!(no_effect["seg"][0]["fx"], json!(0));
    }

    #[test]
    fn targets_include_strip_and_separate_matrix() {
        let none = WledConfig::from_json(&json!({ "enabled": true }));
        assert!(none.targets().is_empty());

        let both = WledConfig::from_json(&json!({
            "enabled": true,
            "host": "192.168.1.50",
            "effect": 5,
            "matrixHost": " 192.168.1.51 ",
            "matrixEffect": 126,
        }));
        let targets = both.targets();
        assert_eq!(targets.len(), 2);
        assert!(!targets[0].matrix);
        assert_eq!(targets[0].base, "http://192.168.1.50");
        assert_eq!(targets[0].effect, 5);
        assert!(targets[1].matrix);
        assert_eq!(targets[1].base, "http://192.168.1.51");
        assert_eq!(targets[1].effect, 126);

        let matrix_only = WledConfig::from_json(&json!({
            "enabled": true,
            "host": "",
            "matrixHost": "10.0.0.2",
            "matrixEffect": 126,
        }));
        let targets = matrix_only.targets();
        assert_eq!(targets.len(), 1);
        assert!(targets[0].matrix);
        assert_eq!(targets[0].base, "http://10.0.0.2");
    }

    #[test]
    fn device_info_reads_leds_and_matrix_from_info() {
        let strip = device_info_from_info(&json!({ "leds": { "count": 60 } }));
        assert_eq!(strip["leds"], json!(60));
        assert_eq!(strip["matrix"], Value::Null);

        let matrix = device_info_from_info(&json!({
            "leds": { "count": 256, "matrix": { "w": 16, "h": 16 } }
        }));
        assert_eq!(matrix["leds"], json!(256));
        assert_eq!(matrix["matrix"], json!({ "w": 16, "h": 16 }));

        assert_eq!(device_info_from_info(&json!({})), empty_device_info());
    }

    #[test]
    fn a_restore_payload_keeps_only_writable_fields() {
        let state = json!({
            "on": true,
            "bri": 120,
            "lor": 1,
            "seg": [{
                "id": 0,
                "col": [[10, 20, 30], [0, 0, 0], [0, 0, 0]],
                "fx": 2,
                "pal": 1,
                "start": 0,
                "stop": 30,
                "sel": true,
            }]
        });
        let restore = restore_payload(&state);
        assert_eq!(restore["on"], json!(true));
        assert_eq!(restore["bri"], json!(120));
        assert!(restore.get("lor").is_none());
        assert_eq!(restore["seg"][0]["fx"], json!(2));
        assert!(restore["seg"][0].get("start").is_none());
    }

    #[test]
    fn idle_between_flashes_is_dark_or_the_users_look_when_rest_is_on() {
        let user_state = json!({
            "on": false,
            "bri": 150,
            "seg": [{ "id": 0, "col": [[10, 20, 30], [0, 0, 0], [0, 0, 0]], "fx": 2 }],
        });
        assert_eq!(
            idle_payload(Some(&user_state), false),
            json!({ "on": false })
        );

        let on = idle_payload(Some(&user_state), true);
        assert_eq!(on["on"], json!(true));
        assert_eq!(on["bri"], json!(150));
        assert_eq!(on["seg"][0]["fx"], json!(2));

        let user_on = json!({ "on": true, "bri": 90, "seg": [{ "id": 0, "fx": 5 }] });
        assert_eq!(idle_payload(Some(&user_on), false), json!({ "on": false }));
        assert_eq!(idle_payload(Some(&user_on), true)["on"], json!(true));
        assert_eq!(idle_payload(None, true), json!({ "on": true }));
    }

    #[test]
    fn matrix_text_payload_uses_scrolling_text_and_speed_zero_freezes_it() {
        let payload = matrix_text_payload("42", [145, 70, 255], 80, 0);
        assert_eq!(payload["on"], json!(true));
        assert_eq!(payload["bri"], json!(204));
        assert_eq!(payload["seg"][0]["fx"], json!(MATRIX_TEXT_EFFECT));
        assert_eq!(payload["seg"][0]["fx"], json!(122));
        assert_eq!(payload["seg"][0]["sx"], json!(0));
        assert_eq!(payload["seg"][0]["n"], json!("42"));
        assert_eq!(payload["seg"][0]["col"][0], json!([145, 70, 255]));

        let scrolling = matrix_text_payload("FOLLOW: \u{7f}nova", [255, 0, 0], 50, 200);
        assert_eq!(scrolling["seg"][0]["sx"], json!(200));
        assert_eq!(scrolling["seg"][0]["n"], json!("FOLLOW:  nova"));
    }

    #[test]
    fn matrix_event_text_formats_known_alerts() {
        assert_eq!(
            matrix_event_text(&json!({ "kind": "follow", "user": "nova" })).as_deref(),
            Some("FOLLOW: nova")
        );
        assert_eq!(
            matrix_event_text(&json!({ "kind": "sub", "user": "loyal" })).as_deref(),
            Some("SUB: loyal")
        );
        assert_eq!(
            matrix_event_text(&json!({ "kind": "donation", "user": "vasya", "amount": 500 }))
                .as_deref(),
            Some("DONATE 500: vasya")
        );
        assert_eq!(
            matrix_event_text(&json!({ "kind": "raid", "user": "art", "viewers": 42 })).as_deref(),
            Some("RAID x42: art")
        );
        assert_eq!(
            matrix_event_text(&json!({ "kind": "gift_sub", "user": "fan", "count": 5 })).as_deref(),
            Some("GIFT x5: fan")
        );
        assert_eq!(
            matrix_event_text(&json!({ "kind": "cheer", "user": "fan", "amount": 250 })).as_deref(),
            Some("CHEER x250: fan")
        );
        assert_eq!(
            matrix_event_text(&json!({ "kind": "reward", "user": "bob" })).as_deref(),
            Some("REWARD: bob")
        );
        assert_eq!(matrix_event_text(&json!({ "kind": "unknown" })), None);
    }

    #[test]
    fn digits_are_drawn_with_serpentine_and_straight_layouts() {
        let glyph = glyph_3x5('0');
        assert!(glyph[0].iter().all(|dot| *dot));
        assert_eq!(glyph[1], [true, false, true]);
        assert!(glyph_3x5(' ').iter().flatten().all(|dot| !*dot));

        let width = 10u32;
        let height = 5u32;
        let color = [10, 20, 30];
        let straight = render_digits(width, height, "1", color, false);
        let serpentine = render_digits(width, height, "1", color, true);
        assert_eq!(straight.len(), (width * height * 3) as usize);
        // Одна цифра 3×5 в матрице 10×5 шириной 10: клетка 4 px, центр — x=3..5.
        let lit = |buffer: &[u8], x: u32, y: u32| -> [u8; 3] {
            let index = ((y * width + x) * 3) as usize;
            [buffer[index], buffer[index + 1], buffer[index + 2]]
        };
        // Строка 0 у «1» — центр клетки, x = 3 + 1 = 4.
        assert_eq!(lit(&straight, 4, 0), color);
        assert_eq!(lit(&straight, 0, 0), [0, 0, 0]);
        // В змейке та же точка на нечётной строке 1 сидит с обратной стороны:
        // x = 4 → столбец 10 - 1 - 4 = 5.
        assert_eq!(lit(&serpentine, 5, 1), color);
        assert_eq!(lit(&straight, 4, 1), color);
        assert_eq!(lit(&serpentine, 4, 1), [0, 0, 0]);
    }

    #[test]
    fn rolling_frame_starts_at_previous_and_ends_at_current() {
        let width = 12u32;
        let height = 7u32;
        let color = [255, 255, 255];
        let (from, to) = align_digits(9, 10);
        assert_eq!(from, " 9");
        assert_eq!(to, "10");

        let start = render_rolling_frame(width, height, &from, &to, 0.0, color, true);
        assert_eq!(start, render_digits(width, height, &from, color, true));
        let end = render_rolling_frame(width, height, &from, &to, 1.0, color, true);
        assert_eq!(end, render_digits(width, height, &to, color, true));

        let middle = render_rolling_frame(width, height, &from, &to, 0.5, color, true);
        assert_eq!(middle.len(), start.len());
        assert_ne!(middle, start);
        assert_ne!(middle, end);
    }

    #[test]
    fn ddp_packet_has_header_and_rgb_payload() {
        let pixels = vec![1u8, 2, 3, 4, 5, 6];
        let packet = ddp_packet(2, 1, &pixels);
        assert_eq!(packet.len(), 10 + 6);
        assert_eq!(&packet[..4], &[0x41, 0x01, 0x00, 0x01]);
        assert_eq!(&packet[4..8], &[0, 0, 0, 0]);
        assert_eq!(&packet[8..10], &[0x00, 0x06]);
        assert_eq!(&packet[10..], &pixels[..]);

        assert_eq!(
            ddp_host("http://192.168.1.51"),
            Some("192.168.1.51".to_string())
        );
        assert_eq!(
            ddp_host("http://wled.local:8080"),
            Some("wled.local".to_string())
        );
        assert_eq!(ddp_host("192.168.1.51"), Some("192.168.1.51".to_string()));
    }

    #[test]
    fn matrix_settings_have_defaults_and_are_parsed() {
        let defaults = WledConfig::from_json(&json!({}));
        assert_eq!(defaults.matrix_idle_mode, "off");
        assert_eq!(defaults.matrix_idle_color, DEFAULT_MATRIX_IDLE_COLOR);
        assert!(defaults.matrix_serpentine);
        assert!(defaults.matrix_event_text);

        let custom = WledConfig::from_json(&json!({
            "matrixIdleMode": "followers",
            "matrixIdleColor": " #FF00AA ",
            "matrixSerpentine": false,
            "matrixEventText": false,
        }));
        assert_eq!(custom.matrix_idle_mode, "followers");
        assert_eq!(custom.matrix_idle_color, "#ff00aa");
        assert!(!custom.matrix_serpentine);
        assert!(!custom.matrix_event_text);

        let bad = WledConfig::from_json(&json!({
            "matrixIdleMode": "nonsense",
            "matrixIdleColor": "zzz",
        }));
        assert_eq!(bad.matrix_idle_mode, "off");
        assert_eq!(bad.matrix_idle_color, DEFAULT_MATRIX_IDLE_COLOR);

        let roundtrip = WledConfig::from_json(&custom.to_json());
        assert_eq!(roundtrip, custom);
    }

    #[test]
    fn goal_strip_settings_and_bar_are_valid() {
        let defaults = WledConfig::from_json(&json!({}));
        assert_eq!(defaults.goal_host, "");
        assert_eq!(defaults.goal_color, DEFAULT_GOAL_COLOR);

        let config = WledConfig::from_json(&json!({
            "goalHost": " 192.168.1.52 ",
            "goalColor": "#00FF88",
        }));
        assert_eq!(config.goal_host, "192.168.1.52");
        assert_eq!(config.goal_color, "#00ff88");

        let bar = render_goal_bar(10, 0.5, [255, 0, 0], 100);
        assert_eq!(bar.len(), 30);
        assert_eq!(&bar[..3], &[255, 0, 0]);
        assert_eq!(&bar[12..15], &[255, 0, 0]);
        assert_eq!(&bar[15..18], &[0, 0, 0]);

        let empty = render_goal_bar(4, 0.0, [255, 255, 255], 100);
        assert!(empty.iter().all(|value| *value == 0));
        let full = render_goal_bar(4, 1.5, [255, 0, 0], 50);
        assert_eq!(&full[..3], &[128, 0, 0]);
        assert!(full.chunks(3).all(|pixel| pixel[0] == 128));

        let info = json!({ "leds": { "count": 60 } });
        assert_eq!(led_count_from_info(&info), Some(60));
        assert_eq!(
            led_count_from_info(&json!({ "leds": { "count": 0 } })),
            None
        );
    }

    #[test]
    fn colors_are_parsed_and_serialized_as_hex() {
        assert_eq!(color_from_hex("#ffd700"), Some([255, 215, 0]));
        assert_eq!(color_from_hex("0F8"), Some([0, 255, 136]));
        assert_eq!(color_from_hex("not-a-color"), None);
        assert_eq!(color_to_hex([255, 215, 0]), "#ffd700");
    }

    #[test]
    fn custom_effects_and_commands_are_parsed_with_clamps() {
        let config = WledConfig::from_json(&json!({
            "effects": [
                { "id": "", "name": "  Победа  ", "color": "#ff0000", "brightness": 500, "effect": -1, "durationMs": 1 },
                { "id": "fx2", "color": "not-a-color", "brightness": 50, "effect": 12, "durationMs": 5000 },
            ],
            "commands": [
                { "id": "c1", "rewardTitle": "  Подсветить  ", "rewardId": "r1", "effectId": "wled_fx_1" },
            ],
        }));
        assert_eq!(config.effects.len(), 2);
        assert_eq!(config.effects[0].id, "wled_fx_1");
        assert_eq!(config.effects[0].name, "Победа");
        assert_eq!(config.effects[0].color, [255, 0, 0]);
        assert_eq!(config.effects[0].brightness, 100);
        assert_eq!(config.effects[0].effect, 0);
        assert_eq!(config.effects[0].duration_ms, 300);
        assert_eq!(config.effects[1].color, DEFAULT_COLOR);
        assert_eq!(config.commands[0].reward_title, "Подсветить");
        assert_eq!(config.commands[0].effect_id, "wled_fx_1");

        let effect = find_effect(&config.effects, "wled_fx_1").expect("эффект");
        assert_eq!(effect.name, "Победа");
        assert!(find_effect(&config.effects, "").is_none());
        assert!(match_command(&config.commands, "", "  подсветить ").is_some());
        assert!(match_command(&config.commands, "r1", "").is_some());
        assert!(match_command(&config.commands, "", "другая").is_none());
    }

    #[test]
    fn every_event_kind_has_a_distinct_color() {
        let kinds = [
            "donation",
            "follow",
            "sub",
            "gift_sub",
            "cheer",
            "raid",
            "hype_train",
            "boosty_sub",
            "boosty_resub",
            "reward",
            "slot_result",
            "wheel_start",
            "wheel_winner",
            "ai",
        ];
        let mut colors: Vec<[u8; 3]> = kinds.iter().map(|kind| color_for_kind(kind)).collect();
        let total = colors.len();
        colors.sort();
        colors.dedup();
        assert_eq!(colors.len(), total);
    }
}
