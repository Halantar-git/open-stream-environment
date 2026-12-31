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
    json!({ "strip": empty_device_info(), "matrix": empty_device_info() })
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

/// Устройство, которое OSE забрал под управление: адрес, исходное состояние
/// пользователя и то, каким устройство должно быть в покое между вспышками.
struct Ownership {
    base: String,
    /// Состояние `/json/state` до того, как OSE к нему прикоснулся.
    state: Value,
    /// Ручное вкл/выкл: `true` — в покое показываем исходный вид пользователя,
    /// `false` — гасим устройство.
    rest_on: bool,
}

/// Что слать устройству в покое между вспышками: погашено или исходный вид
/// пользователя, если его включили руками с пульта или панели.
pub fn idle_payload(state: &Value, rest_on: bool) -> Value {
    if !rest_on {
        return json!({ "on": false });
    }
    let mut payload = restore_payload(state);
    if let Value::Object(map) = &mut payload {
        map.insert("on".to_string(), Value::Bool(true));
    }
    payload
}

/// Задача работнику: вспышка, ручное вкл/выкл, проверка связи или возврат
/// исходного состояния пользователю.
enum WledTask {
    Flash(FlashRequest),
    Power {
        base: String,
        on: bool,
        reply: Option<oneshot::Sender<Result<(), String>>>,
    },
    Probe {
        base: String,
    },
    Release {
        done: Option<std::sync::mpsc::Sender<()>>,
    },
}

/// Работник вспышек: одна очередь на все события.
#[derive(Clone)]
pub struct WledHandle {
    tx: mpsc::UnboundedSender<WledTask>,
}

impl WledHandle {
    pub fn spawn(spawn: SpawnFn, status: StatusFn, device: DeviceFn) -> Self {
        let (tx, mut rx) = mpsc::unbounded_channel::<WledTask>();
        (spawn)(Box::pin(async move {
            let mut owner: Option<Ownership> = None;
            let mut restore_at: Option<tokio::time::Instant> = None;

            loop {
                let deadline = restore_at
                    .unwrap_or_else(|| tokio::time::Instant::now() + Duration::from_secs(3600));
                tokio::select! {
                    command = rx.recv() => {
                        let Some(command) = command else {
                            release_owner(&mut owner).await;
                            break;
                        };
                        match command {
                            WledTask::Flash(request) => {
                                let result = match take_ownership(&mut owner, &request.base).await {
                                    Ok(()) => apply_flash(&request).await,
                                    Err(error) => Err(error),
                                };
                                let ok = result.is_ok();
                                status(&request.base, if ok { "connected" } else { "error" });
                                if let Some(reply) = request.reply {
                                    let _ = reply.send(result);
                                }
                                if ok {
                                    restore_at = Some(
                                        tokio::time::Instant::now()
                                            + Duration::from_millis(request.duration_ms),
                                    );
                                } else if let Some(ownership) = owner.as_ref() {
                                    // Устройство всё равно под управлением OSE —
                                    // неудачная вспышка не повод оставлять чужой вид.
                                    let _ = post_state(
                                        &ownership.base,
                                        &idle_payload(&ownership.state, ownership.rest_on),
                                    )
                                    .await;
                                }
                            }
                            WledTask::Power { base, on, reply } => {
                                // Ручное вкл/выкл — это состояние покоя: после
                                // вспышки возвращаемся к нему, а не к выключенному.
                                restore_at = None;
                                let result = match owner.as_mut() {
                                    Some(ownership) if ownership.base == base => {
                                        ownership.rest_on = on;
                                        post_state(
                                            &base,
                                            &idle_payload(&ownership.state, ownership.rest_on),
                                        )
                                        .await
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
                                        // Успешная проверка — повод забрать устройство:
                                        // запоминаем исходное состояние и гасим ленту
                                        // до первой вспышки.
                                        if take_ownership(&mut owner, &base).await.is_ok() {
                                            if let Some(ownership) = owner.as_ref() {
                                                let _ = post_state(
                                                    &base,
                                                    &idle_payload(
                                                        &ownership.state,
                                                        ownership.rest_on,
                                                    ),
                                                )
                                                .await;
                                            }
                                        }
                                        status(&base, "connected");
                                    }
                                    Err(_) => status(&base, "error"),
                                }
                            }
                            WledTask::Release { done } => {
                                restore_at = None;
                                release_owner(&mut owner).await;
                                if let Some(done) = done {
                                    let _ = done.send(());
                                }
                            }
                        }
                    }
                    _ = tokio::time::sleep_until(deadline), if restore_at.is_some() => {
                        if let Some(ownership) = owner.as_ref() {
                            let _ = post_state(
                                &ownership.base,
                                &idle_payload(&ownership.state, ownership.rest_on),
                            )
                            .await;
                        }
                        restore_at = None;
                    }
                }
            }
        }));
        Self { tx }
    }

    pub fn flash(&self, request: FlashRequest) {
        let _ = self.tx.send(WledTask::Flash(request));
    }

    pub fn power(
        &self,
        base: String,
        on: bool,
        reply: Option<oneshot::Sender<Result<(), String>>>,
    ) {
        let _ = self.tx.send(WledTask::Power { base, on, reply });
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
}

/// Забрать устройство: чужое сначала освободить, у нового запомнить исходное
/// состояние. Повторный вызов для того же адреса ничего не меняет — иначе
/// исходным стало бы уже погашенное OSE состояние.
async fn take_ownership(owner: &mut Option<Ownership>, base: &str) -> Result<(), String> {
    if owner
        .as_ref()
        .map(|ownership| ownership.base == base)
        .unwrap_or(false)
    {
        return Ok(());
    }
    release_owner(owner).await;
    let state = fetch_state(base).await?;
    *owner = Some(Ownership {
        base: base.to_string(),
        state,
        rest_on: false,
    });
    Ok(())
}

/// Вернуть исходное состояние и забыть устройство.
async fn release_owner(owner: &mut Option<Ownership>) {
    if let Some(ownership) = owner.take() {
        let _ = post_state(&ownership.base, &restore_payload(&ownership.state)).await;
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
        assert_eq!(payload["seg"][0]["fx"], json!(3));
        assert_eq!(payload["seg"][0]["col"][0], json!([255, 193, 7]));
        // Палитра из цветов события и скорость/интенсивность сегмента.
        assert_eq!(payload["seg"][0]["pal"], json!(0));
        assert_eq!(payload["seg"][0]["sx"], json!(190));
        assert_eq!(payload["seg"][0]["ix"], json!(64));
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
        assert_eq!(idle_payload(&user_state, false), json!({ "on": false }));

        let on = idle_payload(&user_state, true);
        assert_eq!(on["on"], json!(true));
        assert_eq!(on["bri"], json!(150));
        assert_eq!(on["seg"][0]["fx"], json!(2));

        let user_on = json!({ "on": true, "bri": 90, "seg": [{ "id": 0, "fx": 5 }] });
        assert_eq!(idle_payload(&user_on, false), json!({ "on": false }));
        assert_eq!(idle_payload(&user_on, true)["on"], json!(true));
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
