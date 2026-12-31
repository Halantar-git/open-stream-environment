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
//! Работник хранит исходное состояние (`baseline`) и держит только последнюю
//! вспышку — новая просто сдвигает время возврата.

use std::sync::OnceLock;
use std::time::Duration;

use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, oneshot};

use crate::integrations::twitch_chat_control::SpawnFn;

pub const DEFAULT_BRIGHTNESS: f64 = 80.0;
pub const DEFAULT_EFFECT: f64 = 0.0;
pub const DEFAULT_DURATION_MS: f64 = 3000.0;
pub const MIN_DURATION_MS: f64 = 300.0;
pub const MAX_DURATION_MS: f64 = 30000.0;

/// Настройки интеграции из `config.wled`.
#[derive(Clone, Debug, PartialEq)]
pub struct WledConfig {
    pub enabled: bool,
    pub host: String,
    /// Яркость в процентах: WLED принимает 0..255, а человеку привычнее 0..100.
    pub brightness: u8,
    /// Номер эффекта WLED; 0 — Solid.
    pub effect: u8,
    pub duration_ms: u64,
}

fn number_in(value: Option<&Value>, default: f64, min: f64, max: f64) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
        .unwrap_or(default)
        .clamp(min, max)
}

impl WledConfig {
    pub fn from_json(value: &Value) -> Self {
        let host = value
            .get("host")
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
            duration_ms: number_in(
                value.get("durationMs"),
                DEFAULT_DURATION_MS,
                MIN_DURATION_MS,
                MAX_DURATION_MS,
            )
            .round() as u64,
        }
    }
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
pub fn flash_payload(color: [u8; 3], brightness: u8, effect: u8) -> Value {
    let bri = ((u32::from(brightness.min(100)) * 255 + 50) / 100) as u8;
    json!({
        "on": true,
        "bri": bri,
        "transition": 4,
        "seg": [{
            "col": [[color[0], color[1], color[2]], [color[0], color[1], color[2]], [color[0], color[1], color[2]]],
            "fx": effect,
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
    pub duration_ms: u64,
    pub reply: Option<oneshot::Sender<Result<(), String>>>,
}

/// Команда работнику: вспышка или ручное вкл/выкл ленты.
enum WledCommand {
    Flash(FlashRequest),
    Power {
        base: String,
        on: bool,
        reply: Option<oneshot::Sender<Result<(), String>>>,
    },
}

/// Работник вспышек: одна очередь на все события.
#[derive(Clone)]
pub struct WledHandle {
    tx: mpsc::UnboundedSender<WledCommand>,
}

impl WledHandle {
    pub fn spawn(spawn: SpawnFn) -> Self {
        let (tx, mut rx) = mpsc::unbounded_channel::<WledCommand>();
        (spawn)(Box::pin(async move {
            let mut baseline: Option<(String, Value)> = None;
            let mut restore_at: Option<tokio::time::Instant> = None;

            loop {
                let deadline = restore_at
                    .unwrap_or_else(|| tokio::time::Instant::now() + Duration::from_secs(3600));
                tokio::select! {
                    command = rx.recv() => {
                        let Some(command) = command else { break; };
                        match command {
                            WledCommand::Flash(request) => {
                                let result = apply_flash(&request, &mut baseline).await;
                                let ok = result.is_ok();
                                if let Some(reply) = request.reply {
                                    let _ = reply.send(result);
                                }
                                if ok {
                                    restore_at = Some(
                                        tokio::time::Instant::now()
                                            + Duration::from_millis(request.duration_ms),
                                    );
                                }
                            }
                            WledCommand::Power { base, on, reply } => {
                                // Ручное вкл/выкл отменяет возврат после вспышки:
                                // человек только что сказал, что хочет видеть на
                                // ленте, и старый baseline спорил бы с ним.
                                cancel_restore(&mut baseline, &mut restore_at, &base).await;
                                let result = set_power(&base, on).await;
                                if let Some(reply) = reply {
                                    let _ = reply.send(result);
                                }
                            }
                        }
                    }
                    _ = tokio::time::sleep_until(deadline), if restore_at.is_some() => {
                        if let Some((base, state)) = baseline.take() {
                            let _ = post_state(&base, &restore_payload(&state)).await;
                        }
                        restore_at = None;
                    }
                }
            }
        }));
        Self { tx }
    }

    pub fn flash(&self, request: FlashRequest) {
        let _ = self.tx.send(WledCommand::Flash(request));
    }

    pub fn power(
        &self,
        base: String,
        on: bool,
        reply: Option<oneshot::Sender<Result<(), String>>>,
    ) {
        let _ = self.tx.send(WledCommand::Power { base, on, reply });
    }
}

/// Снять ожидание возврата: чужому устройству вернуть его состояние, а для
/// текущего просто забыть baseline — следующая вспышка снимет новое состояние.
async fn cancel_restore(
    baseline: &mut Option<(String, Value)>,
    restore_at: &mut Option<tokio::time::Instant>,
    base: &str,
) {
    if let Some((old_base, state)) = baseline.take() {
        if old_base != base {
            let _ = post_state(&old_base, &restore_payload(&state)).await;
        }
    }
    *restore_at = None;
}

async fn apply_flash(
    request: &FlashRequest,
    baseline: &mut Option<(String, Value)>,
) -> Result<(), String> {
    let same_host = baseline
        .as_ref()
        .map(|(base, _)| base == &request.base)
        .unwrap_or(false);
    if !same_host {
        // Адрес сменили — старое состояние возвращаем старому устройству,
        // чтобы не оставить его навсегда в цвете вспышки.
        if let Some((base, state)) = baseline.take() {
            let _ = post_state(&base, &restore_payload(&state)).await;
        }
        let state = fetch_state(&request.base).await?;
        *baseline = Some((request.base.clone(), state));
    }

    let payload = flash_payload(request.color, request.brightness, request.effect);
    if let Err(error) = post_state(&request.base, &payload).await {
        // Неудачная вспышка не должна закреплять базовое состояние: иначе
        // следующая попытка считала бы базой чужой цвет.
        if !same_host {
            *baseline = None;
        }
        return Err(error);
    }
    Ok(())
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
            "durationMs": 10,
        }));
        assert!(config.enabled);
        assert_eq!(config.host, "192.168.1.50");
        assert_eq!(config.brightness, 100);
        assert_eq!(config.effect, 0);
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
        let payload = flash_payload([255, 193, 7], 80, 3);
        assert_eq!(payload["on"], json!(true));
        assert_eq!(payload["bri"], json!(204));
        assert_eq!(payload["seg"][0]["fx"], json!(3));
        assert_eq!(payload["seg"][0]["col"][0], json!([255, 193, 7]));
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
