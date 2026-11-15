//! Мелкие помощники протокола: запись события в историю и скрытие колеса.
//!
//! Порт трёх функций из `server/index.js` (`eventTypeForKind`,
//! `toStreamEvent`, `shouldHideWheelAfterSpin`). Живут отдельно от транспорта не
//! ради красоты: это чистые преобразования одних данных в другие, и
//! проверяются они без сокета, настроек и оверлея.
//!
//! Тестовые алерты здесь решать не должны: единственный их источник —
//! [`crate::alerts::build_test_alert`], которому нужен язык интерфейса.
//!
//! Связь с историей: [`to_stream_event`] собирает запись в том самом виде, в
//! котором её хранит `local-db.jsonl` (`storage::history`), — ключи менять
//! нельзя, иначе старые записи и новые перестанут читаться одинаково.

use serde_json::{Map, Value};

use crate::storage::history::{js_key, js_truthy, number_value};

/// Тип события для записи истории: `follow`, `subscription`, `donation`.
///
/// Незнакомый вид остаётся собой — так же, как `kind || "unknown"` в JS.
pub fn event_type_for_kind(kind: &str) -> &str {
    match kind {
        "follow" => "follow",
        "sub" | "gift_sub" => "subscription",
        "donation" => "donation",
        "" => "unknown",
        other => other,
    }
}

/// Скрывать ли колесо после показа победителя.
///
/// Цикл закончен, если это обычный режим или финальный победитель в режиме на
/// выбывание. В остальных случаях следующий спин запускается автоматически, и
/// колесо должно остаться на экране.
pub fn should_hide_wheel_after_spin(giveaway: &Value) -> bool {
    // `giveaway || {}`: не объект и `null` — то же, что пусто.
    let elimination = js_truthy(giveaway.get("eliminationMode"));
    let final_winner = js_truthy(giveaway.get("isFinalWinner"));
    !(elimination && !final_winner)
}

/// Запись события для истории (`local-db.jsonl`).
///
/// Время передаётся снаружи: в JS внутри был `Date.now()`, здесь часы — забота
/// вызывающего, поэтому и запись проверяется точным значением, а не «числом».
pub fn to_stream_event(alert: &Value, is_test: bool, timestamp_ms: i64) -> Value {
    let kind = alert
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default();

    let mut out = Map::new();
    out.insert("timestamp".to_string(), Value::from(timestamp_ms));
    out.insert("type".to_string(), Value::from(event_type_for_kind(kind)));
    // В JS `kind: alert.kind` с `undefined` не доезжает до JSON — поля просто нет.
    if let Some(raw) = alert.get("kind") {
        out.insert("kind".to_string(), raw.clone());
    }
    out.insert("username".to_string(), text_or(alert.get("user"), "Аноним"));
    out.insert("amount".to_string(), number_or_null(alert.get("amount")));
    out.insert(
        "currency".to_string(),
        truthy(alert.get("currency")).unwrap_or(Value::Null),
    );
    out.insert("message".to_string(), text_or(alert.get("message"), ""));
    out.insert("is_test".to_string(), Value::from(is_test));
    out.insert("count".to_string(), number_or_null(alert.get("count")));
    out.insert(
        "tier".to_string(),
        truthy(alert.get("tier")).unwrap_or(Value::Null),
    );
    // Длительность подписки: у новой — 1 месяц, у продления — стаж Twitch.
    // Поля отдельные, чтобы история и повтор алерта не теряли их.
    out.insert("months".to_string(), number_or_null(alert.get("months")));
    out.insert(
        "streak_months".to_string(),
        number_or_null(alert.get("streakMonths")),
    );
    out.insert(
        "resub".to_string(),
        Value::from(js_truthy(alert.get("resub"))),
    );
    // Идентификатор доната на стороне сервиса: по нему «пропущенные» донаты не
    // попадают в историю второй раз (см. `Database::known_source_ids`).
    out.insert(
        "source_id".to_string(),
        alert
            .get("sourceId")
            .filter(|value| !value.is_null())
            .map(js_key)
            .map(Value::from)
            .unwrap_or(Value::Null),
    );
    Value::Object(out)
}

/// `String(value || fallback)`: пустое значение заменяется умолчанием.
fn text_or(value: Option<&Value>, fallback: &str) -> Value {
    if js_truthy(value) {
        Value::from(value.map(js_key).unwrap_or_default())
    } else {
        Value::from(fallback)
    }
}

/// `value || null`: пустое значение даёт `null`.
fn truthy(value: Option<&Value>) -> Option<Value> {
    if js_truthy(value) {
        value.cloned()
    } else {
        None
    }
}

/// `typeof value === "number" ? value : null`.
fn number_or_null(value: Option<&Value>) -> Value {
    match value {
        Some(Value::Number(number)) => number.as_f64().map(number_value).unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_event_type_maps_kinds() {
        assert_eq!(event_type_for_kind("follow"), "follow");
        assert_eq!(event_type_for_kind("sub"), "subscription");
        assert_eq!(event_type_for_kind("gift_sub"), "subscription");
        assert_eq!(event_type_for_kind("donation"), "donation");
        assert_eq!(event_type_for_kind("cheer"), "cheer");
        assert_eq!(event_type_for_kind(""), "unknown");
    }

    #[test]
    fn a_stream_event_record_is_assembled() {
        let record = to_stream_event(
            &json!({ "kind": "sub", "user": "viewer", "count": 2, "tier": "1000" }),
            false,
            1_700_000_000_000,
        );

        assert_eq!(record["timestamp"], json!(1_700_000_000_000i64));
        assert_eq!(record["type"], json!("subscription"));
        assert_eq!(record["kind"], json!("sub"));
        assert_eq!(record["username"], json!("viewer"));
        assert_eq!(record["amount"], Value::Null);
        assert_eq!(record["currency"], Value::Null);
        assert_eq!(record["message"], json!(""));
        assert_eq!(record["is_test"], json!(false));
        assert_eq!(record["count"], json!(2));
        assert_eq!(record["tier"], json!("1000"));
        assert_eq!(record["months"], Value::Null);
        assert_eq!(record["streak_months"], Value::Null);
        assert_eq!(record["resub"], json!(false));
        assert_eq!(record["source_id"], Value::Null);
    }

    #[test]
    fn a_stream_event_falls_back_to_anonymous_and_marks_tests() {
        let record = to_stream_event(&json!({ "kind": "donation", "amount": 10 }), true, 1000);

        assert_eq!(record["username"], json!("Аноним"));
        assert_eq!(record["is_test"], json!(true));
        assert_eq!(record["amount"], json!(10));
        assert_eq!(record["type"], json!("donation"));
        // Признак «пропущенный» едет строкой — конфиг и история хранят так же.
        let recovered =
            to_stream_event(&json!({ "kind": "donation", "sourceId": 42 }), false, 1000);
        assert_eq!(recovered["source_id"], json!("42"));
    }

    #[test]
    fn the_wheel_is_hidden_only_when_the_cycle_is_over() {
        // Обычный режим — прячем после любого победителя.
        assert!(should_hide_wheel_after_spin(
            &json!({ "eliminationMode": false, "isFinalWinner": false })
        ));
        // На выбывание, но победитель финальный — цикл закончен.
        assert!(should_hide_wheel_after_spin(
            &json!({ "eliminationMode": true, "isFinalWinner": true })
        ));
        // На выбывание, есть ещё участники — колесо остаётся для следующего спина.
        assert!(!should_hide_wheel_after_spin(
            &json!({ "eliminationMode": true, "isFinalWinner": false })
        ));
        // Защита от пустого значения.
        assert!(should_hide_wheel_after_spin(&Value::Null));
        assert!(should_hide_wheel_after_spin(&json!({})));
    }
}
