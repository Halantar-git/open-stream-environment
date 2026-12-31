//! Живое состояние диагностики: из него собираются `/healthz` и отчёт для
//! поддержки.
//!
//! Порт той части `server/index.js`, что отвечает на вопрос «что происходит»:
//! отчёт о состоянии (`server/health.js`) собирается из уже посчитанных частей,
//! а отчёт для поддержки — из тех же частей плюс файлы на диске. Чтобы роуты
//! остались тонкими, а состояние — одним объектом, и то и другое живёт здесь.
//!
//! Что есть и чего нет. Есть всё, что уже перенесено: настройки, база, журнал
//! команд, замеры задержек и образцы долгого прогона. Нет — того, что придёт с
//! волной 2: клиентов WebSocket, состояния интеграций, текущей сессии стрима и
//! счётчиков доступа из сети. Нули и пустые объекты на их месте — это правда о
//! текущем состоянии порта, а не заглушка: клиентов действительно нет, а
//! интеграции ещё не подключены. Пометка стоит там, где поле появится.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{json, Map, Value};
use tokio::sync::oneshot;

use crate::alerts::{
    AlertQueue, AlertQueueOptions, ChangeFn, EnqueueMeta, EnqueueOutcome, PlayFn, Rules, TimerId,
};
use crate::integrations::chat_bot_control::{store_from_database, ChatBot};
use crate::integrations::donatex::DonatexControl;
use crate::integrations::donationalerts::{
    GetFn as DonationsGetFn, OAUTH_URL as DA_OAUTH_URL, SUBSCRIBE_URL as DA_SUBSCRIBE_URL,
    USER_URL as DA_USER_URL,
};
use crate::integrations::donationalerts_control::{
    DonationAlertsControl, Oauth, OauthFn, SubscribeFn as DaSubscribeFn,
};
use crate::integrations::longshot_sync::LongshotSync;
use crate::integrations::obs_websocket_control::ObsClient;
use crate::integrations::token_refresh::{TokenRefresher, TokenRefresherConfig};
use crate::integrations::twitch_badges::{self, BadgeMap};
use crate::integrations::twitch_chat::{ChatRateLimiter, ChatSender, CHAT_SEND_INTERVAL_MS};
use crate::integrations::twitch_chat_control::{EmitFn, SpawnFn, TwitchChatControl};
use crate::integrations::twitch_eventsub::SUBSCRIBE_URL;
use crate::integrations::twitch_eventsub_control::{ConfigFn, StatsFn, TwitchEventsControl};
use crate::integrations::twitch_helix::{TokenFuture, Tokens, TOKEN_URL};
use crate::integrations::wled::{self, FlashRequest, WledConfig, WledHandle};
use crate::integrations::youtube_live_control::{
    GetFn, YoutubeConfigFn, YoutubeLiveControl, TOKEN_URL as YOUTUBE_TOKEN_URL,
};
use crate::integrations::{http, token_refresh};
use crate::protocol::event_types;
use crate::server::access::CommandLimiter;
use crate::server::bus::{AccessCounters, ClientRegistry};
use crate::state::runtime::Runtime;
use crate::state::snapshot;
use crate::storage::audit_log::AuditLog;
use crate::storage::config_file::ConfigFile;
use crate::storage::db::Database;
use crate::storage::health::{self, HealthContext, PerfStats};
use crate::storage::history::{js_number_or_zero, js_truthy};
use crate::storage::integrity::RecoveryEvent;
use crate::storage::logger::{LogBus, Logger};
use crate::storage::longrun::{LongRunMonitor, LongRunOptions};
use crate::storage::paths::Storage;
use crate::storage::perf::LagMonitor;
use crate::storage::support_bundle::{self, SupportBundleInput};

/// Имя приложения по умолчанию — как в Electron-версии.
const DEFAULT_APP_NAME: &str = "Open Stream Environment";

/// Сколько последних команд попадает в отчёт для поддержки.
const AUDIT_TAIL: usize = 50;

/// Оболочка окон поверх игры: то, что умеет только главный процесс.
///
/// Сервер (команды и глобальные хоткеи) не создаёт окна сам — он зовёт эти
/// методы, а реализация живёт в `hud.rs` и ставится при старте приложения. Так
/// `server/commands.rs` остаётся без `AppHandle`, как и весь разбор команд.
pub trait HudHost: Send + Sync {
    /// Переключить режим редактирования HUD; вернуть новое состояние.
    fn toggle_hud_edit(&self) -> bool;
    /// Сменить монитор HUD-оверлея (окно пересоздаётся).
    fn hud_display_changed(&self);
    /// Показать/скрыть чат поверх игры.
    fn toggle_chat_hud(&self);
    /// Сменить монитор чата поверх игры.
    fn chat_hud_display_changed(&self);
    /// Обновить геометрию окна чата поверх игры.
    fn chat_hud_config_changed(&self);
    /// Зарегистрировать глобальный хоткей HUD; `false` — не удалось.
    fn register_hud_hotkey(&self, hotkey: &str) -> bool;
    /// Зарегистрировать глобальный хоткей чата поверх игры.
    fn register_chat_hud_hotkey(&self, hotkey: &str) -> bool;
    /// Порт сервера сменился на ходу: окна загружены с прежнего адреса, и их
    /// источник (`Origin`) привязан к старому порту — шина отклонила бы их
    /// переподключение. Реализация переводит окна на новый адрес.
    fn server_port_changed(&self, previous: u16, next: u16);
}

/// Хост сервера: то, что умеет только поднятый слушатель, — смена порта на ходу
/// (порт `switchPort` в `server/index.js`).
///
/// Разбор команд не знает ни о `TcpListener`, ни о фоновой задаче `axum::serve`:
/// он зовёт этот метод, а реализация живёт в `server/mod.rs` и ставится там же,
/// где поднимается сервер. Так `server/commands.rs` остаётся чистым.
pub trait ServerHost: Send + Sync {
    /// Сменить порт на ходу; ответ — `{ ok, port, remoteUrl }`, как у `switchPort`.
    fn switch_port(&self, requested: &Value) -> Value;
}

/// Состояние, из которого собираются оба отчёта.
pub struct Diagnostics {
    storage: Storage,
    app_name: String,
    version: Option<String>,
    /// Момент запуска; от него считается аптайм.
    started_at_ms: i64,
    config: Arc<Mutex<ConfigFile>>,
    database: Arc<Database>,
    audit: AuditLog,
    /// Замеры задержек. Пишет их вызывающий (цикл на tokio), здесь — чтение;
    /// замок нужен, чтобы писатель мог появиться, не меняя тип состояния.
    perf: Mutex<LagMonitor>,
    longrun: LongRunMonitor,
    /// Счётчики рантайма и ход розыгрыша/опроса — живут только в памяти. Под
    /// `Arc`: события шины (статусы связи, камеры) правят их из фоновых задач.
    runtime: Arc<Mutex<Runtime>>,
    /// Подключённые к шине клиенты: по ним считается `byRole`. Под `Arc`, потому
    /// что тот же реестр нужен фоновой задаче чата для рассылки событий.
    clients: Arc<ClientRegistry>,
    /// Ограничитель частоты команд с подменяемыми часами.
    limiter: CommandLimiter,
    /// Отказы доступа за запуск.
    access: AccessCounters,
    /// Случаи порчи за запуск — настройки и база.
    recovery_events: Vec<RecoveryEvent>,
    /// Подключение к чату Twitch: одно за раз, перезапускается настройками.
    twitch_chat: TwitchChatControl,
    /// Наборы значков Twitch «имя/версия → адрес картинки»: наполняется из Helix
    /// (`refresh_twitch_badges`), читается при сборке кадров чата.
    twitch_badges: Arc<Mutex<BadgeMap>>,
    /// Родные смайлы канала `{ name, url }` из Helix (`refresh_twitch_emotes`).
    /// Анонимный чат их не отдаёт: подписки и фолловер-смайлы видит только
    /// авторизованное соединение, поэтому список несёт панели отдельно.
    twitch_emotes: Arc<Mutex<Vec<Value>>>,
    /// Итог последнего запроса смайлов: сколько пришло от канала и от аккаунта
    /// (или почему набор аккаунта не пришёл). Для `emotes` в терминале.
    twitch_emote_report: Arc<Mutex<Value>>,
    /// Отправка в чат и модерация: Helix + обмен токена, сеть настоящая.
    chat_sender: ChatSender,
    /// Чат-бот: движок команд и модерация поверх читателя и `ChatSender`.
    chat_bot: Arc<ChatBot>,
    /// События Twitch (EventSub): follow/sub/cheer и баллы канала.
    twitch_events: TwitchEventsControl,
    /// Донаты DonationAlerts: Centrifugo, OAuth и подписка.
    donation_alerts: DonationAlertsControl,
    /// Донаты DonateX: SignalR-хаб по external token.
    donatex: DonatexControl,
    /// YouTube Live: поиск эфира и опрос чата.
    youtube: YoutubeLiveControl,
    /// Текущая сессия стрима (или `None`): её время — граница «этого стрима».
    current_session: Arc<Mutex<Option<Value>>>,
    /// Гостевые камеры: приглашения и signaling. Под `Arc`: исходящее
    /// соединение гостя живёт в фоновой задаче.
    guests: Arc<crate::server::guest::GuestHub>,
    /// OBS WebSocket: подключение и запросы.
    obs: Arc<ObsClient>,
    /// WLED: вспышки по событиям стрима (см. `integrations::wled`). Два
    /// работника: у ленты и матрицы свои исходные состояния и возврат.
    wled: WledHandle,
    /// Второе устройство WLED — матрица; пустой адрес в настройках означает,
    /// что она не подключена.
    wled_matrix: WledHandle,
    /// Третье устройство WLED — отдельная лента для шкалы цели доната.
    wled_goal: WledHandle,
    /// Статусы обоих устройств и общий статус службы.
    wled_statuses: Arc<Mutex<WledStatuses>>,
    /// Что WLED сообщает о себе в `/json/info` по каждому устройству:
    /// `{ strip: {...}, matrix: {...} }`. Под `Arc`: заполняется из фоновой задачи.
    wled_devices: Arc<Mutex<Value>>,
    /// Адреса, которые работники WLED уже забрали под управление: по их смене
    /// старое устройство освобождается и получает вид пользователя обратно.
    wled_bases: Mutex<WledBases>,
    /// Очередь алертов: одна на приложение, отдаёт алерты по одному.
    alert_queue: Arc<AlertQueue>,
    /// Целевая сцена, куда вернуться после заставки (пока играет видео).
    pending_video: Mutex<Option<Value>>,
    /// Трек, который сейчас играет страница музыкального виджета DonateX.
    /// Нужен, чтобы после перезагрузки источника в OBS карточка сразу
    /// показала трек, а не ждала следующего изменения: очередь у сервиса,
    /// и событие доната к нам может больше не прийти.
    donatex_music_now: Mutex<Option<Value>>,
    /// Текущий Hype Train: уровень и прогресс. Хранится, чтобы виджет после
    /// перезагрузки источника в OBS сразу показал поезд, а не ждал вклада.
    /// `None` — поезда нет.
    hype_train: Arc<Mutex<Option<Value>>>,
    /// Цикл «Колеса Фортуны»: спин, автоспин и автоскрытие (порт таймеров
    /// `createServer` из `index.js`).
    wheel: Arc<WheelCycle>,
    /// Синхронизация Longshot (таймер Executive Hangar): анкер и ленивый опрос.
    longshot: Arc<LongshotSync>,
    /// Курсы валют: нужны, чтобы донат в долларах пополнял цель в рублях
    /// (см. `integrations::exchange_rates`).
    rates: crate::integrations::exchange_rates::Shared,
    /// Идёт ли сейчас добор пропущенных донатов (защита от параллельных вызовов).
    recovering: Arc<AtomicBool>,
    /// Куда уходит журнал служб: в панель (`terminal_log`/`debug_log`).
    log_bus: Arc<dyn LogBus>,
    /// Фактический порт сервера; 0 — ещё не привязан.
    port: AtomicU16,
    /// Адрес пульта; считается при старте и при смене кода доступа.
    remote_url: Mutex<String>,
    /// Режим редактирования HUD: `true` — окно ловит мышь, `false` — сквозной клик.
    hud_edit_mode: AtomicBool,
    /// Оболочка окон поверх игры; ставится один раз при старте приложения.
    hud: OnceLock<Arc<dyn HudHost>>,
    /// Живой слушатель; ставится там же, где сервер поднимается (`server::spawn`).
    server: OnceLock<Arc<dyn ServerHost>>,
    /// Смена сцены по награде канала — полный `SCENE_SET` (маппинг сцен,
    /// заставка). Ставится оболочкой при старте, потому что нужен
    /// `Arc<Diagnostics>`.
    remote_scene: Arc<OnceLock<RemoteSceneFn>>,
    /// Нативное уведомление о событии стрима — как `onStreamAlert` в `main.js`.
    /// Ставится оболочкой: нужно окно приложения и плагин уведомлений.
    notifier: Arc<OnceLock<NotifyFn>>,
}

/// Обработчик смены сцены по событию шины (`reward_scene_request`).
pub type RemoteSceneFn = Arc<dyn Fn(Value) + Send + Sync>;

/// Обработчик нативного уведомления о событии стрима.
pub type NotifyFn = Arc<dyn Fn(&Value) + Send + Sync>;

impl Diagnostics {
    /// Открыть настройки и базу рядом с ними.
    ///
    /// Ошибку возвращаем только тогда, когда недоступен шаблон поставки: без
    /// него не развернуть настройки, и молча стартовать не с чем (см.
    /// `config_file`).
    pub fn open(storage: Storage) -> std::io::Result<Self> {
        let config = ConfigFile::open(&storage)?;
        // Под `Arc`: база нужна и состоянию, и счётчику варнов модерации.
        let database = Arc::new(Database::open(&storage));

        // События порчи собирает вызывающий: у `integrity` нет общего списка.
        let mut recovery_events = Vec::new();
        if let Some(event) = config.recovery_event() {
            recovery_events.push(event.clone());
        }
        if let Some(event) = database.recovery_event() {
            recovery_events.push(event.clone());
        }

        let clients = Arc::new(ClientRegistry::new());
        let log_bus: Arc<dyn LogBus> = Arc::new(ClientLogBus {
            clients: Arc::clone(&clients),
        });
        // Системное хранилище недоступно — секреты лягут на диск открытым
        // текстом. На Windows/Keychain сюда не заходим; на остальных системах
        // скажем один раз, иначе запись секретов в открытом виде была бы молчаливой.
        if let Some(text) = config.secrets().protection_warning() {
            Logger::new("secret-store", Some(Arc::clone(&log_bus))).warn(text, None);
        }
        let initialized = config.value().clone();
        let config = Arc::new(Mutex::new(config));
        let alert_queue = build_alert_queue(Arc::clone(&config), Arc::clone(&clients));
        let chat_sender = build_chat_sender(Arc::clone(&config));
        let chat_bot = {
            let config = Arc::clone(&config);
            let twitch: Arc<dyn Fn() -> Value + Send + Sync> = Arc::new(move || {
                config
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .get("twitch")
                    .cloned()
                    .unwrap_or(Value::Null)
            });
            Arc::new(ChatBot::new(
                chat_sender.clone(),
                spawn_task(),
                Arc::new(|| chrono::Utc::now().timestamp_millis()),
                twitch,
                store_from_database(Arc::clone(&database)),
            ))
        };
        let twitch_events = TwitchEventsControl::new(
            Arc::new(crate::integrations::twitch_chat_socket::websocket_connect),
            build_eventsub_subscribe(Arc::clone(&config), twitch_tokens(Arc::clone(&config))),
            spawn_task(),
        )
        .with_reconnect(Duration::from_millis(
            crate::integrations::twitch_eventsub_control::RECONNECT_DELAY_MS,
        ))
        .with_stats(build_initial_stats(
            Arc::clone(&config),
            twitch_tokens(Arc::clone(&config)),
        ));
        let donation_alerts = {
            let tokens = donation_alerts_tokens(
                Arc::clone(&config),
                configured_port(&initialized).unwrap_or(8710),
            );
            let get_token = Arc::clone(&tokens.ensure);
            DonationAlertsControl::new(
                Arc::new(crate::integrations::twitch_chat_socket::donationalerts_connect),
                build_da_oauth(tokens.clone()),
                build_da_subscribe(tokens),
                get_token,
                spawn_task(),
            )
        };
        let donatex = DonatexControl::new(
            Arc::new(crate::integrations::twitch_chat_socket::donatex_connect),
            donatex_token(Arc::clone(&config)),
            {
                let config = Arc::clone(&config);
                Arc::new(move || {
                    config
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .get("donatex")
                        .and_then(|service| service.get("aiAlert"))
                        .map(|value| js_truthy(Some(value)))
                        .unwrap_or(true)
                })
            },
            spawn_task(),
            Logger::new("donatex", Some(Arc::clone(&log_bus))),
        );
        let obs = {
            let config = Arc::clone(&config);
            let reader: Arc<dyn Fn() -> Value + Send + Sync> = Arc::new(move || {
                config
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .get("obs")
                    .cloned()
                    .unwrap_or(Value::Null)
            });
            Arc::new(ObsClient::new(
                Arc::new(crate::integrations::twitch_chat_socket::websocket_connect),
                spawn_task(),
                reader,
            ))
        };
        let youtube = {
            let get: GetFn = Arc::new(http::bearer_get_text);
            let tokens = youtube_tokens(Arc::clone(&config));
            let reader: YoutubeConfigFn = {
                let config = Arc::clone(&config);
                Arc::new(move || {
                    config
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .get("youtube")
                        .cloned()
                        .unwrap_or(Value::Null)
                })
            };
            YoutubeLiveControl::new(get, tokens, reader, spawn_task())
        };

        let runtime = Arc::new(Mutex::new(Runtime::new(
            chrono::Utc::now().timestamp_millis(),
            &initialized,
        )));
        let wled_statuses = Arc::new(Mutex::new(WledStatuses::default()));
        let wled_devices = Arc::new(Mutex::new(wled::empty_devices_info()));
        let wled = WledHandle::spawn(
            spawn_task(),
            wled_status_callback(&config, &wled_statuses, &runtime, &clients, WledRole::Strip),
            wled_device_callback(&config, &wled_devices, &clients, WledRole::Strip),
        );
        let wled_matrix = WledHandle::spawn(
            spawn_task(),
            wled_status_callback(
                &config,
                &wled_statuses,
                &runtime,
                &clients,
                WledRole::Matrix,
            ),
            wled_device_callback(&config, &wled_devices, &clients, WledRole::Matrix),
        );
        let wled_goal = WledHandle::spawn(
            spawn_task(),
            wled_status_callback(&config, &wled_statuses, &runtime, &clients, WledRole::Goal),
            wled_device_callback(&config, &wled_devices, &clients, WledRole::Goal),
        );
        let wheel = WheelCycle::new(
            Arc::clone(&runtime),
            Arc::clone(&clients),
            Arc::clone(&log_bus),
        );
        // Longshot: каждый новый снимок кладём в рантайм (оттуда он попадает в
        // `STATE`) и рассылаем кадром `longshot_update` — как `onUpdate` в JS.
        let longshot = {
            let runtime = Arc::clone(&runtime);
            let clients = Arc::clone(&clients);
            Arc::new(
                LongshotSync::new()
                    .with_fetch(Arc::new(http::fetch_json))
                    .with_on_update(Arc::new(move |snapshot: &Value| {
                        let value = {
                            let mut runtime =
                                runtime.lock().unwrap_or_else(|error| error.into_inner());
                            runtime.set_longshot(snapshot)
                        };
                        let frame = json!({
                            "type": event_types::LONGSHOT_UPDATE,
                            "payload": { "longshot": value },
                        })
                        .to_string();
                        clients.broadcast_text(&frame);
                    })),
            )
        };

        let diagnostics = Self {
            storage,
            app_name: DEFAULT_APP_NAME.to_string(),
            version: Some(env!("CARGO_PKG_VERSION").to_string()),
            started_at_ms: chrono::Utc::now().timestamp_millis(),
            runtime,
            config,
            database,
            audit: AuditLog::new(None, None, None),
            perf: Mutex::new(LagMonitor::new("event loop", None)),
            longrun: LongRunMonitor::new(LongRunOptions::default()),
            clients,
            limiter: CommandLimiter::new(None, None, None),
            access: AccessCounters::new(),
            recovery_events,
            twitch_chat: TwitchChatControl::new(
                Arc::new(crate::integrations::twitch_chat_socket::websocket_connect),
                spawn_task(),
            )
            // tmi.js переподключается сам — повторяем это поведение.
            .with_reconnect(Duration::from_millis(
                crate::integrations::twitch_chat_control::RECONNECT_DELAY_MS,
            )),
            twitch_badges: Arc::new(Mutex::new(BadgeMap::new())),
            twitch_emotes: Arc::new(Mutex::new(Vec::new())),
            twitch_emote_report: Arc::new(Mutex::new(Value::Null)),
            chat_sender,
            chat_bot,
            twitch_events,
            donation_alerts,
            donatex,
            youtube,
            current_session: Arc::new(Mutex::new(None)),
            guests: Arc::new(crate::server::guest::GuestHub::new()),
            obs,
            wled,
            wled_matrix,
            wled_goal,
            wled_statuses,
            wled_devices,
            wled_bases: Mutex::new(WledBases::default()),
            alert_queue,
            pending_video: Mutex::new(None),
            donatex_music_now: Mutex::new(None),
            hype_train: Arc::new(Mutex::new(None)),
            wheel,
            longshot,
            rates: crate::integrations::exchange_rates::shared(),
            recovering: Arc::new(AtomicBool::new(false)),
            log_bus,
            port: AtomicU16::new(0),
            remote_url: Mutex::new(String::new()),
            hud_edit_mode: AtomicBool::new(false),
            hud: OnceLock::new(),
            server: OnceLock::new(),
            remote_scene: Arc::new(OnceLock::new()),
            notifier: Arc::new(OnceLock::new()),
        };
        diagnostics.refresh_wled_status();
        Ok(diagnostics)
    }

    pub fn storage(&self) -> &Storage {
        &self.storage
    }

    /// Настройки под замком: команды шины их меняют, отчёты читают.
    pub fn config(&self) -> std::sync::MutexGuard<'_, ConfigFile> {
        self.config
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    pub fn database(&self) -> &Database {
        &self.database
    }

    pub fn audit(&self) -> &AuditLog {
        &self.audit
    }

    /// Замеры задержек: их пишет тот, кто ставит таймер.
    pub fn perf(&self) -> &Mutex<LagMonitor> {
        &self.perf
    }

    pub fn longrun(&self) -> &LongRunMonitor {
        &self.longrun
    }

    /// Счётчики рантайма: их правят команды шины, читает снимок.
    pub fn runtime(&self) -> std::sync::MutexGuard<'_, Runtime> {
        self.runtime
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    pub fn clients(&self) -> &ClientRegistry {
        self.clients.as_ref()
    }

    pub fn limiter(&self) -> &CommandLimiter {
        &self.limiter
    }

    pub fn access(&self) -> &AccessCounters {
        &self.access
    }

    /// Реестр клиентов под `Arc` — нужен фоновым задачам для рассылки.
    pub fn clients_arc(&self) -> Arc<ClientRegistry> {
        Arc::clone(&self.clients)
    }

    /// Слоты гостевых камер и их приглашения.
    pub fn guests(&self) -> &crate::server::guest::GuestHub {
        &self.guests
    }

    /// Тот же хаб под `Arc` — для фонового исходящего соединения гостя.
    pub fn guests_arc(&self) -> Arc<crate::server::guest::GuestHub> {
        Arc::clone(&self.guests)
    }

    /// Адрес публичного signaling для облачных приглашений.
    pub fn guest_signal_url(&self) -> String {
        self.config()
            .get("guest_signal_url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(crate::state::config::DEFAULT_GUEST_SIGNAL_URL)
            .trim_end_matches('/')
            .to_string()
    }

    /// Новостная лента стоит на паузе: новое окно оверлея должно узнать это
    /// сразу, а не ждать следующей команды.
    pub fn ticker_paused(&self) -> bool {
        self.config()
            .get("ticker_paused")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// Цикл колеса — общее состояние для команд панели и действий пульта.
    pub fn wheel(&self) -> &Arc<WheelCycle> {
        &self.wheel
    }

    /// Поставить обработчик смены сцены по награде канала (полный `SCENE_SET`).
    pub fn set_remote_scene_handler(&self, handler: RemoteSceneFn) {
        let _ = self.remote_scene.set(handler);
    }

    /// Обработчик смены сцены по награде канала, если оболочка его уже поставила.
    pub fn remote_scene(&self) -> Option<RemoteSceneFn> {
        self.remote_scene.get().cloned()
    }

    /// Поставить обработчик нативных уведомлений о событиях стрима.
    pub fn set_notifier(&self, notifier: NotifyFn) {
        let _ = self.notifier.set(notifier);
    }

    /// Как событие шины доходит до клиентов и до состояния.
    ///
    /// `connection_status` ещё и обновляет службы в рантайме (как
    /// `bus.on("connection_status")` в JS): из этого поля собирается
    /// `integrations` в отчёте, поэтому без него статусы чата и событий жили бы
    /// только в рассылке.
    fn bus_emit(&self) -> EmitFn {
        let clients = Arc::clone(&self.clients);
        let runtime = Arc::clone(&self.runtime);
        Arc::new(move |event: Value| {
            if event["type"].as_str() == Some(event_types::CONNECTION_STATUS) {
                let service = event["payload"]["service"].as_str().unwrap_or("");
                let status = event["payload"]["status"].as_str().unwrap_or("");
                if !service.is_empty() {
                    runtime
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .set_connection_status(service, status);
                }
            }
            clients.broadcast_text(&event.to_string());
        })
    }

    /// Отправка в чат и модерация (клон дешёвый: внутренности под `Arc`).
    pub fn chat_sender(&self) -> ChatSender {
        self.chat_sender.clone()
    }

    /// Настройки Twitch на момент вызова.
    pub fn twitch_config(&self) -> Value {
        self.config().get("twitch").cloned().unwrap_or(Value::Null)
    }

    /// Включён ли сервис в настройках. По умолчанию включён: флага может не
    /// оказаться у конфига, который не проходил нормализацию.
    fn service_enabled(&self, service: &str) -> bool {
        self.config()
            .get(service)
            .and_then(|value| value.get("enabled"))
            != Some(&Value::Bool(false))
    }

    /// Создать клип Twitch; результат придёт кадром `twitch_action_result`
    /// (`action: "clip"`), как `.then(...)` в JS.
    pub fn create_clip(&self) {
        let post = http::helix_post(Arc::clone(&self.config));
        let tokens = twitch_tokens(Arc::clone(&self.config));
        let twitch = self.twitch_config();
        let clients = Arc::clone(&self.clients);
        std::mem::drop(tauri::async_runtime::spawn(async move {
            let result =
                crate::integrations::twitch_helix::create_clip(&post, &tokens, &twitch).await;
            clients.broadcast_text(&action_frame("clip", result).to_string());
        }));
    }

    /// Поставить маркер стрима; результат — тем же кадром с `action: "marker"`.
    pub fn create_marker(&self, description: &str) {
        let post = http::helix_post(Arc::clone(&self.config));
        let tokens = twitch_tokens(Arc::clone(&self.config));
        let twitch = self.twitch_config();
        let clients = Arc::clone(&self.clients);
        let description = description.to_string();
        std::mem::drop(tauri::async_runtime::spawn(async move {
            let result = crate::integrations::twitch_helix::create_marker(
                &post,
                &tokens,
                &twitch,
                &description,
            )
            .await;
            clients.broadcast_text(&action_frame("marker", result).to_string());
        }));
    }

    /// Прочитать название/категорию/теги/описание с Twitch и YouTube; результат —
    /// кадром `stream_info_result` с `action: "load"`.
    pub fn load_stream_info(&self) {
        let twitch_get = http::helix_get_authed(Arc::clone(&self.config));
        let twitch_tokens = twitch_tokens(Arc::clone(&self.config));
        let twitch = self.twitch_config();
        let youtube_get: crate::integrations::youtube_stream_info::JsonGetFn =
            Arc::new(http::bearer_get_json);
        let youtube_tokens = youtube_tokens(Arc::clone(&self.config));
        let clients = Arc::clone(&self.clients);
        // Выключенный сервис не трогаем вовсе: его ответ вернётся отметкой
        // `disabled`, и панель про него промолчит.
        let twitch_on = self.service_enabled("twitch");
        let youtube_on = self.service_enabled("youtube");
        std::mem::drop(tauri::async_runtime::spawn(async move {
            let (twitch_result, youtube_result) = tokio::join!(
                async {
                    if !twitch_on {
                        return service_disabled();
                    }
                    crate::integrations::twitch_helix::load_channel(
                        &twitch_get,
                        &twitch_tokens,
                        &twitch,
                    )
                    .await
                },
                async {
                    if !youtube_on {
                        return service_disabled();
                    }
                    crate::integrations::youtube_stream_info::load_info(
                        &youtube_get,
                        &youtube_tokens,
                    )
                    .await
                },
            );
            let payload = json!({
                "action": "load",
                "twitch": twitch_result,
                "youtube": youtube_result,
            });
            clients.broadcast_text(&stream_info_frame(payload).to_string());
        }));
    }

    /// Обновить название/категорию/теги/описание одной командой; результат —
    /// кадром `stream_info_result` с `action: "apply"`.
    pub fn apply_stream_info(
        &self,
        title: String,
        description: String,
        twitch_category: String,
        twitch_tags: String,
        youtube_category: String,
    ) {
        let twitch_patch = http::helix_patch(Arc::clone(&self.config));
        let twitch_get = http::helix_get_authed(Arc::clone(&self.config));
        let twitch_tokens = twitch_tokens(Arc::clone(&self.config));
        let twitch = self.twitch_config();
        let tags = crate::integrations::twitch_helix::parse_tags(&twitch_tags);
        let youtube_get: crate::integrations::youtube_stream_info::JsonGetFn =
            Arc::new(http::bearer_get_json);
        let youtube_put: crate::integrations::youtube_stream_info::JsonPutFn =
            Arc::new(http::bearer_put_json);
        let youtube_tokens = youtube_tokens(Arc::clone(&self.config));
        let clients = Arc::clone(&self.clients);
        // Правка уходит только включённым сервисам: выключенный ничего не
        // получает, а панель не показывает его в строке статуса.
        let twitch_on = self.service_enabled("twitch");
        let youtube_on = self.service_enabled("youtube");
        std::mem::drop(tauri::async_runtime::spawn(async move {
            let (twitch_result, youtube_result) = tokio::join!(
                async {
                    if !twitch_on {
                        return service_disabled();
                    }
                    crate::integrations::twitch_helix::update_channel(
                        &twitch_patch,
                        &twitch_get,
                        &twitch_tokens,
                        &twitch,
                        &title,
                        &twitch_category,
                        &tags,
                    )
                    .await
                },
                async {
                    if !youtube_on {
                        return service_disabled();
                    }
                    crate::integrations::youtube_stream_info::apply_info(
                        &youtube_get,
                        &youtube_put,
                        &youtube_tokens,
                        &title,
                        &description,
                        &youtube_category,
                    )
                    .await
                },
            );
            let payload = json!({
                "action": "apply",
                "twitch": twitch_result,
                "youtube": youtube_result,
            });
            clients.broadcast_text(&stream_info_frame(payload).to_string());
        }));
    }

    /// Подсказки категорий для поля «Категория»: Twitch ищет по названию,
    /// YouTube — по списку разделов региона. Результат — кадром
    /// `stream_categories_result` с тем же `query`: панель по нему понимает,
    /// к какому запросу относится ответ (набранное уже могло измениться).
    pub fn search_stream_categories(&self, service: String, query: String) {
        let config = Arc::clone(&self.config);
        let clients = Arc::clone(&self.clients);
        let twitch = self.twitch_config();
        std::mem::drop(tauri::async_runtime::spawn(async move {
            let result = if service == "youtube" {
                let get: crate::integrations::youtube_stream_info::JsonGetFn =
                    Arc::new(http::bearer_get_json);
                let tokens = youtube_tokens(config);
                crate::integrations::youtube_stream_info::search_categories(&get, &tokens, &query)
                    .await
            } else {
                let get = http::helix_get_authed(Arc::clone(&config));
                let tokens = twitch_tokens(config);
                crate::integrations::twitch_helix::search_categories(&get, &tokens, &twitch, &query)
                    .await
            };
            let payload = json!({
                "service": service,
                "query": query,
                "ok": result.get("ok").cloned().unwrap_or(Value::Bool(false)),
                "items": result.get("items").cloned().unwrap_or(json!([])),
            });
            let frame = json!({
                "type": event_types::STREAM_CATEGORIES_RESULT,
                "payload": payload,
            });
            clients.broadcast_text(&frame.to_string());
        }));
    }

    /// Подтянуть донаты, пришедшие пока приложение было выключено, — как
    /// `recoverDonations`. Запрос только по кнопке: у DonationAlerts лимит 60
    /// запросов в минуту, а живые донаты приходят сокетом.
    pub fn recover_donations(&self, limit: Option<f64>) {
        if self.recovering.swap(true, Ordering::SeqCst) {
            let frame = json!({
                "type": event_types::ALERT_QUEUE_UPDATE,
                "payload": {
                    "queue": self.queue_snapshot(),
                    "recover": { "ok": false, "error": "in_progress", "count": 0 },
                },
            });
            self.clients.broadcast_text(&frame.to_string());
            return;
        }

        // `Math.max(1, Math.min(100, Number(limit) || 30))`.
        let limit = match limit {
            Some(value) if value != 0.0 => value,
            _ => 30.0,
        }
        .clamp(1.0, 100.0) as i64;

        let get: DonationsGetFn = Arc::new(http::bearer_get_outcome);
        let access_token = self.donation_alerts.access_token();
        let database = Arc::clone(&self.database);
        let emit = self.integration_emit();
        let clients = Arc::clone(&self.clients);
        let queue = Arc::clone(&self.alert_queue);
        let config = Arc::clone(&self.config);
        let recovering = Arc::clone(&self.recovering);
        let log = self.logger("donationalerts");

        log.debug("fetching missed donations", None);
        std::mem::drop(tauri::async_runtime::spawn(async move {
            let token = access_token.await.unwrap_or_default();
            let result =
                crate::integrations::donationalerts::fetch_recent_donations(&get, &token, limit, 1)
                    .await;
            recovering.store(false, Ordering::SeqCst);

            if !js_truthy(result.get("ok")) {
                let error = result.get("error").cloned().unwrap_or(Value::Null);
                log.warn(
                    "missed donations fetch failed",
                    Some(&json!({ "error": error })),
                );
                clients.broadcast_text(&queue_report(
                    &queue,
                    &config,
                    json!({ "ok": false, "error": error }),
                ));
                return;
            }

            // Новым считается донат, id которого нет в истории: id стабилен у
            // сервиса, а время — нет. Показанные сервисом тоже пропускаем.
            let known = database.known_source_ids(None);
            let donations = result
                .get("donations")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let checked = donations.len();
            let missed = missed_donations(&donations, &known);

            // Через шину, а не сразу в очередь: подтянутый донат — настоящий донат,
            // он должен попасть и в историю (с `source_id`), и в цель сбора.
            for donation in &missed {
                emit(json!({
                    "type": event_types::ALERT,
                    "payload": {
                        "kind": "donation",
                        "user": donation.get("user").cloned().unwrap_or(Value::Null),
                        "amount": donation.get("amount").cloned().unwrap_or(Value::Null),
                        "currency": donation.get("currency").cloned().unwrap_or(Value::Null),
                        "message": donation.get("message").cloned().unwrap_or(Value::Null),
                        "sourceId": donation.get("sourceId").cloned().unwrap_or(Value::Null),
                        "recovered": true,
                    },
                }));
            }

            log.success(
                "missed donations fetched",
                Some(&json!({ "count": missed.len(), "checked": checked })),
            );
            clients.broadcast_text(&queue_report(
                &queue,
                &config,
                json!({ "ok": true, "count": missed.len() }),
            ));
        }));
    }

    /// Как событие шины доходит до клиентов и до состояния, а сообщения чата —
    /// ещё и до чат-бота.
    fn chat_emit(&self) -> EmitFn {
        let base = self.bus_emit();
        let bot = Arc::clone(&self.chat_bot);
        let database = Arc::clone(&self.database);
        let session = Arc::clone(&self.current_session);
        let runtime = Arc::clone(&self.runtime);
        let config = Arc::clone(&self.config);
        let clients = Arc::clone(&self.clients);
        let badges = Arc::clone(&self.twitch_badges);
        Arc::new(move |mut event: Value| {
            if event["type"].as_str() == Some(event_types::CHAT_MESSAGE) {
                // Картинки значков нужны только рассылке: боту и истории хватит имён.
                {
                    let map = badges.lock().unwrap_or_else(|error| error.into_inner());
                    if let Some(payload) = event.get_mut("payload") {
                        twitch_badges::add_badge_images(&map, payload);
                    }
                }
                let message = &event["payload"];
                bot.handle_message(message);
                apply_chat_side_effects(message, &database, &session, &runtime, &config, &clients);
            }
            base(event);
        })
    }

    /// Пересобрать чат-бота по текущим настройкам (включение, канал, команды).
    pub fn restart_chat_bot(&self) {
        let (chat_bot, channel, started_at) = {
            let config = self.config();
            (
                config.get("chatBot").cloned().unwrap_or(Value::Null),
                config
                    .get("twitch")
                    .and_then(|twitch| twitch.get("channel"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                self.runtime().started_at(),
            )
        };
        self.chat_bot.restart(&chat_bot, &channel, Some(started_at));
    }

    /// События интеграций: статусы службы — как у чата, остальное — обработчики
    /// шины (`index.js` вешает их на `bus.on`).
    fn integration_emit(&self) -> EmitFn {
        let base = self.bus_emit();
        let ctx = self.bus_context();
        Arc::new(move |event: Value| {
            if event["type"].as_str() == Some(event_types::CONNECTION_STATUS) {
                base(event);
            } else {
                apply_bus_event(&event, &ctx);
            }
        })
    }

    /// То, чем пользуются обработчики шины: настройки, рантайм, очередь, клиенты,
    /// OBS, база и два внешних обработчика (смена сцены, уведомление).
    fn bus_context(&self) -> BusContext {
        BusContext {
            config: Arc::clone(&self.config),
            runtime: Arc::clone(&self.runtime),
            queue: Arc::clone(&self.alert_queue),
            clients: Arc::clone(&self.clients),
            obs: Arc::clone(&self.obs),
            wled: self.wled.clone(),
            wled_matrix: self.wled_matrix.clone(),
            wled_goal: self.wled_goal.clone(),
            database: Arc::clone(&self.database),
            chat_bot: Arc::clone(&self.chat_bot),
            remote_scene: Arc::clone(&self.remote_scene),
            notifier: Arc::clone(&self.notifier),
            rates: Arc::clone(&self.rates),
            hype_train: Arc::clone(&self.hype_train),
        }
    }

    /// Перезапустить EventSub по текущим настройкам — как `restartTwitchEvents`.
    pub fn restart_twitch_events(&self) {
        let (enabled, configured) = {
            let config = self.config();
            let twitch = config.get("twitch");
            let enabled = twitch
                .map(|twitch| js_truthy(twitch.get("enabled")))
                .unwrap_or(false);
            // Без токена и broadcasterId подключаться некуда — как в JS.
            let configured = twitch
                .map(|twitch| {
                    js_truthy(twitch.get("userAccessToken"))
                        && js_truthy(twitch.get("broadcasterId"))
                })
                .unwrap_or(false);
            (enabled, configured)
        };
        let reader: ConfigFn = {
            let config = Arc::clone(&self.config);
            Arc::new(move || {
                Value::Object(
                    config
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .value()
                        .clone(),
                )
            })
        };
        if enabled && !configured {
            // Служба включена, но не настроена: «не настроено», без подключения.
            self.twitch_events.stop();
            let status = json!({
                "type": event_types::CONNECTION_STATUS,
                "payload": { "service": "twitchEvents", "status": "not_configured" },
            });
            (self.integration_emit())(status);
            return;
        }
        self.twitch_events
            .restart(enabled, reader, self.integration_emit());
    }

    /// Перезапустить DonationAlerts по текущим настройкам.
    pub fn restart_donation_alerts(&self) {
        let enabled = {
            let config = self.config();
            config
                .get("donationAlerts")
                .map(|service| js_truthy(service.get("enabled")))
                .unwrap_or(false)
        };
        self.donation_alerts
            .restart(enabled, self.integration_emit());
    }

    /// Перезапустить DonateX по текущим настройкам.
    pub fn restart_donatex(&self) {
        let enabled = {
            let config = self.config();
            config
                .get("donatex")
                .map(|service| js_truthy(service.get("enabled")))
                .unwrap_or(false)
        };
        self.donatex.restart(enabled, self.integration_emit());
    }

    /// Перезапустить OBS по текущим настройкам.
    pub fn restart_obs(&self) {
        let enabled = {
            let config = self.config();
            config
                .get("obs")
                .map(|obs| js_truthy(obs.get("enabled")))
                .unwrap_or(false)
        };
        self.obs.restart(enabled, self.integration_emit());
    }

    /// Перезапустить YouTube Live по текущим настройкам.
    pub fn restart_youtube(&self) {
        let enabled = {
            let config = self.config();
            config
                .get("youtube")
                .map(|service| js_truthy(service.get("enabled")))
                .unwrap_or(false)
        };
        self.youtube.restart(enabled, self.youtube_emit());
    }

    /// Сохранить токены Twitch и перезапустить EventSub — хвост возврата из
    /// авторизации, как `hooks.onTwitchConnected` в JS.
    ///
    /// Замок настроек берём на время записи и отпускаем до перезапуска: он
    /// читает настройки сам, а `Mutex` здесь не реентерабельный.
    pub fn save_twitch_tokens_and_restart(&self, patch: &Value) {
        {
            let mut config = self.config();
            crate::state::config::save_twitch_tokens(&mut config, patch);
        }
        self.restart_twitch_events();
        // Новый токен мог принести новые права: заново забираем значки и
        // смайлы (без `user:read:emotes` чужой набор каналов не даётся).
        self.refresh_twitch_badges();
        self.refresh_twitch_emotes();
        self.broadcast_state();
    }

    /// Сохранить токены DonationAlerts и перезапустить службу.
    pub fn save_donation_alerts_tokens_and_restart(&self, patch: &Value) {
        {
            let mut config = self.config();
            crate::state::config::save_donation_alerts_tokens(&mut config, patch);
        }
        self.restart_donation_alerts();
    }

    /// Сохранить токены YouTube и перезапустить службу.
    pub fn save_youtube_tokens_and_restart(&self, patch: &Value) {
        {
            let mut config = self.config();
            crate::state::config::save_youtube_tokens(&mut config, patch);
        }
        self.restart_youtube();
    }

    // ---- Longshot (таймер Executive Hangar) ----

    /// Есть ли в раскладке видимый таймер Executive Hangar (роль «timer»: и 2D
    /// `timer`, и 3D `grimhex-timer`). Смотрим и оверлей, и раскладки сцен:
    /// таймер может стоять только на «Разговоре» или «Начале».
    pub fn has_timer_widget(&self) -> bool {
        let config = self.config();
        crate::state::layout::has_timer_widget(&self.database, &config)
    }

    /// Ленивый опрос Longshot: включаем, только пока в раскладке есть видимый
    /// таймер, и при включении сразу тянем свежий анкер — как `syncLongshotActivity`.
    pub fn sync_longshot_activity(&self) {
        let want = self.has_timer_widget();
        let was = self.longshot.is_active();
        self.longshot.set_active(want);
        if want && !was {
            self.refresh_longshot();
        }
    }

    /// Сходить за конфигом Longshot — кнопка «Обновить» (`cmd_refresh_longshot`).
    pub fn refresh_longshot(&self) {
        let longshot = Arc::clone(&self.longshot);
        std::mem::drop(tauri::async_runtime::spawn(async move {
            longshot.refresh().await;
        }));
    }

    /// Запустить фоновый опрос Longshot: раз в интервал, только пока он активен.
    pub fn start_longshot_poll(&self) {
        let longshot = Arc::clone(&self.longshot);
        let interval_ms = longshot.interval_ms().max(1) as u64;
        std::mem::drop(tauri::async_runtime::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_millis(interval_ms));
            loop {
                ticker.tick().await;
                if longshot.is_active() {
                    longshot.refresh().await;
                }
            }
        }));
    }

    /// Следить за текущим треком DonateX, когда звук играет их виджет.
    ///
    /// Наш виджет узнаёт о музыке из события доната, но очередь DonateX
    /// может играть трек, который пришёл раньше, был запущен в кабинете
    /// или уже сменился после доната. Пока в раскладке есть видимый виджет
    /// музыки и в настройках задана ссылка на музыкальный виджет, сервер
    /// спрашивает `/v1/music/current` и присылает оверлею смену трека.
    ///
    /// Карточку ведёт именно опрос: пока трек есть в ответе, он висит на
    /// экране, а гаснет по `music_control: stop`, когда сервис говорит, что
    /// музыки больше нет. Поэтому у алерта с `musicLink` при подключённом
    /// виджете DonateX таймера на 20 секунд нет — иначе карточка пропадала бы
    /// посреди трека, а опрос о том же треке уже молчит.
    pub fn start_donatex_music_poll(self: &Arc<Self>) {
        let diagnostics = Arc::clone(self);
        std::mem::drop(tauri::async_runtime::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(5));
            let mut last: Option<String> = None;
            // Опрос выключили — гасим карточку один раз, а не каждые пять секунд.
            let mut idle_sent = false;
            let mut was_active = false;
            loop {
                ticker.tick().await;
                if !diagnostics.donatex_music_poll_active() {
                    if was_active {
                        was_active = false;
                        last = None;
                        idle_sent = true;
                        diagnostics.clear_donatex_music_now();
                        diagnostics.broadcast_music_control("stop");
                    }
                    continue;
                }
                if !was_active {
                    // Только включили: если музыки нет, надо снять карточку,
                    // оставшуюся от прошлого трека или алерта.
                    was_active = true;
                    idle_sent = false;
                }
                let token = diagnostics.donatex_external_token();
                if token.is_empty() {
                    continue;
                }
                match crate::integrations::donatex::fetch_music_current(&token).await {
                    Ok(Some(mut track)) => {
                        idle_sent = false;
                        let link = track
                            .get("musicLink")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        if link.is_empty() || last.as_deref() == Some(link.as_str()) {
                            continue;
                        }
                        last = Some(link.clone());
                        // Название тянем только при смене трека: DonateX его
                        // не отдаёт, а в карточке нужен не голый адрес.
                        if let Some(title) =
                            crate::integrations::donatex::youtube_title_cached(&link).await
                        {
                            if let Some(map) = track.as_object_mut() {
                                map.insert("musicTitle".to_string(), Value::from(title));
                            }
                        }
                        // `silent` — карточка только показывает трек: звук и
                        // очередь остаются у страницы DonateX.
                        if let Some(map) = track.as_object_mut() {
                            map.insert("silent".to_string(), Value::Bool(true));
                        }
                        let frame = json!({
                            "type": event_types::MUSIC_PLAY,
                            "payload": track,
                        })
                        .to_string();
                        // Запомнить трек: перезагрузка источника в OBS не должна
                        // оставлять карточку пустой до следующей смены трека.
                        *diagnostics
                            .donatex_music_now
                            .lock()
                            .unwrap_or_else(|error| error.into_inner()) = Some(track.clone());
                        diagnostics.clients().broadcast_text(&frame);
                    }
                    Ok(None) => {
                        last = None;
                        if !idle_sent {
                            idle_sent = true;
                            diagnostics.clear_donatex_music_now();
                            diagnostics.broadcast_music_control("stop");
                        }
                    }
                    // Сеть моргнула — не гасим уже показанный трек.
                    Err(_) => {}
                }
            }
        }));
    }

    /// Нужен ли опрос музыки: DonateX включён, ссылка на их виджет задана
    /// и в раскладке есть что обновлять.
    fn donatex_music_poll_active(&self) -> bool {
        let config = self.config();
        let donatex = config.get("donatex");
        if !donatex
            .map(|service| js_truthy(service.get("enabled")))
            .unwrap_or(false)
        {
            return false;
        }
        let has_link = donatex
            .and_then(|service| service.get("widgets"))
            .and_then(|widgets| widgets.get("music"))
            .map(crate::state::js_string)
            .is_some_and(|link| !link.trim().is_empty());
        has_link && crate::state::layout::has_music_widget(&self.database, &config)
    }

    pub fn donatex_external_token(&self) -> String {
        self.config()
            .get("donatex")
            .and_then(|service| service.get("externalToken"))
            .map(crate::state::js_string)
            .unwrap_or_default()
    }

    fn broadcast_music_control(&self, action: &str) {
        let frame = json!({
            "type": event_types::MUSIC_CONTROL,
            "payload": { "action": action },
        })
        .to_string();
        self.clients().broadcast_text(&frame);
    }

    /// Загрузить курсы валют при старте и обновлять их в фоне. Без курсов
    /// донат в чужой валюте цель не двигает, поэтому первая загрузка идёт
    /// сразу, а после неудачи повторяется заметно быстрее суточного цикла.
    pub fn start_exchange_rates(&self) {
        use crate::integrations::exchange_rates;

        let rates = Arc::clone(&self.rates);
        let logger = self.logger("rates");
        std::mem::drop(tauri::async_runtime::spawn(async move {
            loop {
                let delay = match exchange_rates::fetch().await {
                    Some(values) => {
                        let count = values.len();
                        exchange_rates::store(&rates, values);
                        logger.info(
                            "курсы валют загружены",
                            Some(&json!({ "currencies": count })),
                        );
                        exchange_rates::REFRESH_EVERY_SECS
                    }
                    None => {
                        logger.warn("курсы валют недоступны", None);
                        exchange_rates::RETRY_IN_SECS
                    }
                };
                tokio::time::sleep(Duration::from_secs(delay)).await;
            }
        }));
    }

    // ---- Окна поверх игры ----

    /// Поставить оболочку окон поверх игры — один раз при старте приложения.
    pub fn install_hud(&self, host: Arc<dyn HudHost>) {
        let _ = self.hud.set(host);
    }

    fn hud_host(&self) -> Option<Arc<dyn HudHost>> {
        self.hud.get().cloned()
    }

    /// Поставить хост сервера — там же, где поднимается слушатель, один раз.
    pub fn install_server(&self, host: Arc<dyn ServerHost>) {
        let _ = self.server.set(host);
    }

    /// Хост сервера, если он уже поднят.
    pub fn server_host(&self) -> Option<Arc<dyn ServerHost>> {
        self.server.get().cloned()
    }

    /// Сообщить оболочке, что сервер переехал на другой порт: окна надо
    /// перевести на новый адрес, иначе шина отклонит их переподключение.
    pub fn server_port_changed(&self, previous: u16, next: u16) {
        if let Some(host) = self.hud_host() {
            host.server_port_changed(previous, next);
        }
    }

    /// Разослать кадр `{ type, payload }` всем клиентам.
    pub fn broadcast(&self, kind: &str, payload: Value) {
        let text = json!({ "type": kind, "payload": payload }).to_string();
        self.clients.broadcast_text(&text);
    }

    /// Переключить режим редактирования HUD — сюда смотрит и команда панели, и
    /// глобальный хоткей.
    pub fn toggle_hud_edit_mode(&self) {
        if let Some(host) = self.hud_host() {
            let enabled = host.toggle_hud_edit();
            self.set_hud_edit_mode(enabled);
        }
    }

    /// Запомнить режим редактирования и сообщить клиентам — как `setHudEditMode`.
    pub fn set_hud_edit_mode(&self, enabled: bool) -> bool {
        self.hud_edit_mode.store(enabled, Ordering::SeqCst);
        self.broadcast(event_types::HUD_EDIT_MODE, json!({ "enabled": enabled }));
        enabled
    }

    /// Текущий режим редактирования HUD.
    pub fn hud_edit_mode(&self) -> bool {
        self.hud_edit_mode.load(Ordering::SeqCst)
    }

    /// Включить/выключить захват камеры — сюда смотрит и глобальный хоткей,
    /// и переключатель в свойствах виджета. Возвращает новое состояние.
    ///
    /// Флаг хранится в базе, поэтому выключенная камера не включится сама
    /// после перезапуска — для приватности это важнее, чем сброс к умолчанию.
    pub fn toggle_camera_enabled(&self) -> bool {
        let current = self.database.camera_config();
        let enabled = current
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let config = self
            .database
            .save_camera_config(Some(&json!({ "enabled": !enabled })));
        self.broadcast(
            event_types::OVERLAY_CAMERA_CONFIG,
            json!({ "config": config }),
        );
        !enabled
    }

    /// Окно HUD пересоздаётся на другом мониторе.
    pub fn hud_display_changed(&self) {
        if let Some(host) = self.hud_host() {
            host.hud_display_changed();
        }
    }

    /// Показать/скрыть чат поверх игры.
    pub fn toggle_chat_hud(&self) {
        if let Some(host) = self.hud_host() {
            host.toggle_chat_hud();
        }
    }

    /// Окно чата поверх игры пересоздаётся на другом мониторе.
    pub fn chat_hud_display_changed(&self) {
        if let Some(host) = self.hud_host() {
            host.chat_hud_display_changed();
        }
    }

    /// Геометрия окна чата поверх игры изменилась.
    pub fn chat_hud_config_changed(&self) {
        if let Some(host) = self.hud_host() {
            host.chat_hud_config_changed();
        }
    }

    /// Зарегистрировать хоткей HUD. Без оболочки — `true`: в JS отсутствие
    /// `onSetHudHotkey` тоже означает «пропустить и сохранить».
    pub fn register_hud_hotkey(&self, hotkey: &str) -> bool {
        match self.hud_host() {
            Some(host) => host.register_hud_hotkey(hotkey),
            None => true,
        }
    }

    /// Зарегистрировать хоткей чата поверх игры.
    pub fn register_chat_hud_hotkey(&self, hotkey: &str) -> bool {
        match self.hud_host() {
            Some(host) => host.register_chat_hud_hotkey(hotkey),
            None => true,
        }
    }

    /// События YouTube: статус — как у остальных служб, сообщения чата — ещё и
    /// чат-боту (не-Twitch он отсеивает сам), алерты — обработчикам шины.
    fn youtube_emit(&self) -> EmitFn {
        let base = self.chat_emit();
        let ctx = self.bus_context();
        Arc::new(move |event: Value| {
            let kind = event["type"].as_str().unwrap_or("");
            if kind == event_types::CHAT_MESSAGE || kind == event_types::CONNECTION_STATUS {
                base(event);
            } else {
                apply_bus_event(&event, &ctx);
            }
        })
    }

    /// Клиент OBS — команды камер и сцены идут через него.
    pub fn obs(&self) -> Arc<ObsClient> {
        Arc::clone(&self.obs)
    }

    /// Создать в OBS недостающие сцены и положить в них оверлей.
    ///
    /// Команда панели синхронная, а запросы к OBS асинхронные, поэтому работа
    /// уходит в фон, а итог возвращается кадром `obs_scenes_setup`. Имена сцен
    /// сохраняются в настройках: после этого пульт переключает их без ручного
    /// ввода.
    pub fn setup_obs_scenes(&self, defaults: Value) {
        let obs = self.obs();
        let port = self.port();
        let config = Arc::clone(&self.config);
        let clients = Arc::clone(&self.clients);
        std::mem::drop(tauri::async_runtime::spawn(async move {
            let payload = match obs.setup_scenes(&defaults, port).await {
                Ok(report) => {
                    let scene_map = report.get("sceneMap").cloned().unwrap_or_else(|| json!({}));
                    {
                        let mut config = config.lock().unwrap_or_else(|error| error.into_inner());
                        crate::state::config::set_obs_config(
                            &mut config,
                            &json!({ "sceneMap": scene_map }),
                        );
                    }
                    let mut payload = report;
                    payload["ok"] = json!(true);
                    payload
                }
                Err(error) => json!({ "ok": false, "error": error }),
            };
            let frame = json!({ "type": event_types::OBS_SCENES_SETUP, "payload": payload });
            clients.broadcast_text(&frame.to_string());
        }));
    }

    /// Запустить звук саундборда (кнопка панели и внешние триггеры): ищем звук в
    /// настройках и рассылаем `soundboard_play`, как `triggerSoundboardSound`.
    pub fn trigger_soundboard(&self, sound_id: &str, user: &str) -> bool {
        let payload = {
            let config = self.config();
            soundboard_payload(&config, sound_id, user)
        };
        let Some(payload) = payload else {
            return false;
        };
        broadcast_clients(&self.clients, event_types::SOUNDBOARD_PLAY, payload);
        true
    }

    /// Проверить медиа-правило доната: панель просит проиграть его сейчас.
    /// Работает и при выключенной секции — пользователь как раз настраивает её.
    pub fn test_donation_media(&self, rule_id: &str) -> bool {
        let payload = {
            let config = self.config();
            crate::state::donation_media::test_payload(&config, rule_id)
        };
        let Some(payload) = payload else {
            return false;
        };
        broadcast_clients(&self.clients, event_types::DONATION_MEDIA_PLAY, payload);
        true
    }

    /// Вспышка WLED по виду события: цвет берётся из таблицы, остальное — из
    /// настроек. Выключенная интеграция или пустой адрес — молча ничего.
    pub fn flash_wled(&self, kind: &str) {
        flash_wled_for_event(kind, &self.config, &self.wled, &self.wled_matrix);
    }

    /// Проверочная вспышка белым: панель, «Отладка» и пульт ждут ответ
    /// кадром `wled_result`.
    pub fn test_wled_and_report(&self) {
        self.test_wled_effect_and_report("");
    }

    /// Проверочная вспышка: `effect_id` — свой эффект из настроек, пустой id —
    /// белым цветом с общими яркостью, эффектом и длительностью.
    pub fn test_wled_effect_and_report(&self, effect_id: &str) {
        let (tx, rx) = oneshot::channel();
        if effect_id.is_empty() {
            self.wled_flash([255, 255, 255], Some(tx));
        } else {
            self.wled_effect_flash(effect_id, Some(tx));
        }
        self.report_wled("test", json!({ "effectId": effect_id }), rx);
    }

    /// Проверочная вспышка цветом вида события: тот же цвет и те же настройки,
    /// что в настоящем алерте, но без карточки и очереди.
    pub fn test_wled_kind_and_report(&self, kind: &str) {
        let (tx, rx) = oneshot::channel();
        self.wled_flash(wled::color_for_kind(kind), Some(tx));
        self.report_wled("test", json!({ "kind": kind }), rx);
    }

    /// Включить или выключить ленту или матрицу с итогом в `wled_result`.
    /// `target`: `strip`, `matrix` или пусто/`all` — оба устройства.
    pub fn wled_power_and_report(&self, on: bool, target: &str) {
        let (tx, rx) = oneshot::channel();
        let target = normalize_wled_target(target);
        self.wled_power(on, target, Some(tx));
        self.report_wled("power", json!({ "on": on, "target": target }), rx);
    }

    /// Настройки ленты WLED: границы и умолчания — в `WledConfig`.
    pub fn wled_config(&self) -> WledConfig {
        let config = self.config();
        WledConfig::from_json(config.get("wled").unwrap_or(&Value::Null))
    }

    /// Пересчитать статус WLED по настройкам: выключена — `disabled`, без
    /// адресов — `not_configured`, с адресами — проверить каждое устройство.
    /// Зовётся при старте, после смены настроек и импорта.
    pub fn refresh_wled_status(&self) {
        let config = self.wled_config();
        if !config.enabled {
            // Интеграцию выключили — устройства возвращаются к виду пользователя.
            self.sync_wled_bases(None, None, None);
            {
                let mut statuses = self
                    .wled_statuses
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                statuses.strip = None;
                statuses.matrix = None;
                statuses.goal = None;
            }
            store_wled_devices(
                &self.wled_devices,
                &self.clients,
                wled::empty_devices_info(),
            );
            publish_wled_status(
                &self.wled_statuses,
                &self.runtime,
                &self.clients,
                "disabled",
            );
            return;
        }
        let strip = wled::base_url(&config.host);
        let matrix = wled::base_url(&config.matrix_host);
        let goal = wled::base_url(&config.goal_host);
        self.sync_wled_bases(strip.clone(), matrix.clone(), goal.clone());
        {
            let mut statuses = self
                .wled_statuses
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            statuses.strip = strip.as_ref().map(|_| "connecting".to_string());
            statuses.matrix = matrix.as_ref().map(|_| "connecting".to_string());
            statuses.goal = goal.as_ref().map(|_| "connecting".to_string());
        }
        // Устройство без адреса теряет старые сведения о себе.
        let devices = {
            let mut guard = self
                .wled_devices
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if let Value::Object(map) = &mut *guard {
                if strip.is_none() {
                    map.insert("strip".to_string(), wled::empty_device_info());
                }
                if matrix.is_none() {
                    map.insert("matrix".to_string(), wled::empty_device_info());
                }
                if goal.is_none() {
                    map.insert("goal".to_string(), wled::empty_device_info());
                }
            }
            guard.clone()
        };
        let frame = json!({ "type": event_types::WLED_DEVICE, "payload": devices });
        self.clients.broadcast_text(&frame.to_string());
        let combined = {
            let statuses = self
                .wled_statuses
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            combined_wled_status(&statuses)
        };
        publish_wled_status(&self.wled_statuses, &self.runtime, &self.clients, combined);
        if let Some(base) = strip {
            self.wled.probe(base);
        }
        if let Some(base) = matrix {
            self.wled_matrix.probe(base);
        }
        if let Some(base) = goal {
            self.wled_goal.probe(base);
        }
        self.sync_wled_matrix_idle(&config);
        self.sync_wled_goal();
    }

    /// Передать матрице текущее число фолловеров: при включённом экране
    /// счётчика она покажет его в покое, а при выключенном — вернётся к
    /// обычному покою.
    fn sync_wled_matrix_idle(&self, config: &WledConfig) {
        let count = self
            .runtime
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .follower_count()
            .filter(|value| *value >= 0.0)
            .map(|value| value.round() as u64);
        if let Some(request) = wled_matrix_followers_request(config, count) {
            self.wled_matrix.update_matrix_followers(request);
        }
    }

    /// Передать ленте цели доната текущую долю сбора.
    pub fn sync_wled_goal(&self) {
        sync_wled_goal_progress(&self.config, &self.wled_goal);
    }

    /// Отдать устройство пользователю на время работы с родным веб-интерфейсом
    /// WLED или забрать обратно. На паузе OSE возвращает устройству исходное
    /// состояние и больше его не трогает.
    pub fn set_wled_paused(&self, target: &str, paused: bool) {
        let roles: Vec<WledRole> = match normalize_wled_target(target) {
            "strip" => vec![WledRole::Strip],
            "matrix" => vec![WledRole::Matrix],
            "goal" => vec![WledRole::Goal],
            _ => vec![WledRole::Strip, WledRole::Matrix, WledRole::Goal],
        };
        for role in roles {
            let handle = match role {
                WledRole::Strip => &self.wled,
                WledRole::Matrix => &self.wled_matrix,
                WledRole::Goal => &self.wled_goal,
            };
            if paused {
                handle.set_paused(true);
                handle.release(None);
            } else {
                handle.set_paused(false);
                self.resume_wled_role(role);
            }
        }
    }

    /// Забрать устройство обратно после паузы: проверка заново запоминает
    /// текущее состояние WLED (возможно, изменённое в его интерфейсе) как
    /// исходное и возвращает рабочий покой OSE.
    fn resume_wled_role(&self, role: WledRole) {
        let config = self.wled_config();
        match role {
            WledRole::Strip => {
                if let Some(base) = wled::base_url(&config.host) {
                    self.wled.probe(base);
                }
            }
            WledRole::Matrix => {
                if let Some(base) = wled::base_url(&config.matrix_host) {
                    self.wled_matrix.probe(base);
                    self.sync_wled_matrix_idle(&config);
                }
            }
            WledRole::Goal => {
                if let Some(base) = wled::base_url(&config.goal_host) {
                    self.wled_goal.probe(base);
                    self.sync_wled_goal();
                }
            }
        }
    }

    /// Освободить устройство, если его адрес сменился или пропал: работник
    /// вернёт исходное состояние старому адресу.
    fn sync_wled_bases(&self, strip: Option<String>, matrix: Option<String>, goal: Option<String>) {
        let mut bases = self
            .wled_bases
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if bases.strip != strip {
            self.wled.release(None);
            bases.strip = strip;
        }
        if bases.matrix != matrix {
            self.wled_matrix.release(None);
            bases.matrix = matrix;
        }
        if bases.goal != goal {
            self.wled_goal.release(None);
            bases.goal = goal;
        }
    }

    /// Вернуть всем устройствам исходное состояние пользователя при выходе.
    /// Ждём недолго: закрытие приложения не должно висеть на недоступной ленте.
    pub fn release_wled(&self) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.wled.release(Some(tx.clone()));
        self.wled_matrix.release(Some(tx.clone()));
        self.wled_goal.release(Some(tx));
        let deadline = std::time::Instant::now() + Duration::from_millis(1500);
        for _ in 0..3 {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() || rx.recv_timeout(left).is_err() {
                break;
            }
        }
        // Работник мог не успеть (рантайм уже остановлен) — возвращаем
        // исходные состояния напрямую с коротким таймаутом.
        self.wled.restore_baselines_blocking();
        self.wled_matrix.restore_baselines_blocking();
        self.wled_goal.restore_baselines_blocking();
        let mut bases = self
            .wled_bases
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        bases.strip = None;
        bases.matrix = None;
        bases.goal = None;
    }

    fn wled_flash(&self, color: [u8; 3], reply: Option<oneshot::Sender<Result<(), String>>>) {
        let config = self.wled_config();
        let style = wled::FlashStyle {
            color,
            brightness: config.brightness,
            speed: config.speed,
            intensity: config.intensity,
            duration_ms: config.duration_ms,
            effect: None,
        };
        self.wled_dispatch(&config, style, reply);
    }

    fn wled_effect_flash(
        &self,
        effect_id: &str,
        reply: Option<oneshot::Sender<Result<(), String>>>,
    ) {
        let config = self.wled_config();
        let Some(effect) = wled::find_effect(&config.effects, effect_id) else {
            if let Some(reply) = reply {
                let _ = reply.send(Err("unknown effect".to_string()));
            }
            return;
        };
        let style = wled::FlashStyle {
            color: effect.color,
            brightness: effect.brightness,
            speed: config.speed,
            intensity: config.intensity,
            duration_ms: effect.duration_ms,
            effect: Some(effect.effect),
        };
        self.wled_dispatch(&config, style, reply);
    }

    /// Разослать вспышку по всем настроенным устройствам (лента и матрица).
    /// Если устройств несколько, итог в `reply` — общий: ошибка любого из них
    /// считается ошибкой команды.
    fn wled_dispatch(
        &self,
        config: &WledConfig,
        style: wled::FlashStyle,
        reply: Option<oneshot::Sender<Result<(), String>>>,
    ) {
        if !config.enabled {
            if let Some(reply) = reply {
                let _ = reply.send(Err("disabled".to_string()));
            }
            return;
        }
        let targets = config.targets();
        if targets.is_empty() {
            if let Some(reply) = reply {
                let _ = reply.send(Err("no host".to_string()));
            }
            return;
        }
        let wants_reply = reply.is_some();
        let mut receivers = Vec::new();
        for target in targets {
            let handle = if target.matrix {
                &self.wled_matrix
            } else {
                &self.wled
            };
            let (tx, rx) = if wants_reply {
                let (tx, rx) = oneshot::channel();
                (Some(tx), Some(rx))
            } else {
                (None, None)
            };
            handle.flash(FlashRequest {
                base: target.base,
                color: style.color,
                brightness: style.brightness,
                effect: style.effect.unwrap_or(target.effect),
                speed: style.speed,
                intensity: style.intensity,
                duration_ms: style.duration_ms,
                reply: tx,
            });
            if let Some(rx) = rx {
                receivers.push(rx);
            }
        }
        let Some(reply) = reply else {
            return;
        };
        std::mem::drop(tauri::async_runtime::spawn(async move {
            let _ = reply.send(join_wled_results(receivers).await);
        }));
    }

    fn wled_power(
        &self,
        on: bool,
        target: &'static str,
        reply: Option<oneshot::Sender<Result<(), String>>>,
    ) {
        let config = self.wled_config();
        if !config.enabled {
            if let Some(reply) = reply {
                let _ = reply.send(Err("disabled".to_string()));
            }
            return;
        }
        let targets: Vec<_> = config
            .targets()
            .into_iter()
            .filter(|device| match target {
                "strip" => !device.matrix,
                "matrix" => device.matrix,
                _ => true,
            })
            .collect();
        if targets.is_empty() {
            if let Some(reply) = reply {
                let _ = reply.send(Err(match target {
                    "strip" => "no strip",
                    "matrix" => "no matrix",
                    _ => "no host",
                }
                .to_string()));
            }
            return;
        }
        let wants_reply = reply.is_some();
        let mut receivers = Vec::new();
        for target in targets {
            let handle = if target.matrix {
                &self.wled_matrix
            } else {
                &self.wled
            };
            let (tx, rx) = if wants_reply {
                let (tx, rx) = oneshot::channel();
                (Some(tx), Some(rx))
            } else {
                (None, None)
            };
            handle.power(
                target.base,
                on,
                tx,
                Some(target.effect),
                config.speed,
                config.intensity,
            );
            if let Some(rx) = rx {
                receivers.push(rx);
            }
        }
        let Some(reply) = reply else {
            return;
        };
        std::mem::drop(tauri::async_runtime::spawn(async move {
            let _ = reply.send(join_wled_results(receivers).await);
        }));
    }

    fn report_wled(
        &self,
        action: &'static str,
        extra: Value,
        rx: oneshot::Receiver<Result<(), String>>,
    ) {
        let clients = Arc::clone(&self.clients);
        let log = self.logger("wled");
        std::mem::drop(tauri::async_runtime::spawn(async move {
            let result = match rx.await {
                Ok(result) => result,
                Err(_) => Err("worker stopped".to_string()),
            };
            let mut out = Map::new();
            out.insert("action".to_string(), Value::from(action));
            if let Value::Object(fields) = extra {
                for (key, value) in fields {
                    out.insert(key, value);
                }
            }
            match result {
                Ok(()) => {
                    out.insert("ok".to_string(), Value::Bool(true));
                    log.success("wled command done", Some(&Value::Object(out.clone())));
                }
                Err(error) => {
                    out.insert("ok".to_string(), Value::Bool(false));
                    out.insert("error".to_string(), Value::from(error));
                    log.warn("wled command failed", Some(&Value::Object(out.clone())));
                }
            }
            let frame = json!({
                "type": event_types::WLED_RESULT,
                "payload": Value::Object(out),
            });
            clients.broadcast_text(&frame.to_string());
        }));
    }

    /// Перезапустить чтение чата Twitch по текущим настройкам.
    ///
    /// Зовётся при старте приложения, при смене канала и по кнопке
    /// «переподключить» — как `restartTwitchChat` в JS. Пустой канал даёт
    /// `not_configured`, выключенный сервис — `disabled`; события уходят в шину.
    pub fn restart_twitch_chat(&self) {
        let (enabled, channel) = {
            let config = self.config();
            let twitch = config.get("twitch");
            (
                twitch
                    .map(|twitch| js_truthy(twitch.get("enabled")))
                    .unwrap_or(false),
                twitch
                    .and_then(|twitch| twitch.get("channel"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            )
        };
        self.twitch_chat
            .restart(enabled, &channel, self.chat_emit());
        // Значки и смайлы Twitch меняются редко: обновляем вместе с чатом —
        // на старте, при смене канала и по кнопке «переподключить».
        self.refresh_twitch_badges();
        self.refresh_twitch_emotes();
    }

    /// Забрать смайлы Twitch (набор канала и наборы аккаунта) и обновить кэш.
    ///
    /// Анонимному IRC они не видны, поэтому без этого списка в чате оставались
    /// текстом смайлы даже своего канала — «ldogmanOk» из такой истории.
    pub fn refresh_twitch_emotes(&self) {
        let get = http::helix_get_authed(Arc::clone(&self.config));
        let tokens = twitch_tokens(Arc::clone(&self.config));
        let twitch = self.twitch_config();
        let cache = Arc::clone(&self.twitch_emotes);
        let report_cache = Arc::clone(&self.twitch_emote_report);
        let clients = Arc::clone(&self.clients);
        let log = self.logger("twitch");
        std::mem::drop(tauri::async_runtime::spawn(async move {
            // Набор канала и наборы аккаунта (каналы, на которые он подписан):
            // вторые приходят ошибкой, если токен выдан без `user:read:emotes`.
            let (channel, user) = tokio::join!(
                crate::integrations::twitch_helix::load_channel_emotes(&get, &tokens, &twitch),
                crate::integrations::twitch_helix::load_user_emotes(&get, &tokens, &twitch),
            );
            // Оба запроса могут ответить ошибкой по отдельности: канал без
            // авторизации, аккаунт — без scope `user:read:emotes`. В отчёте
            // поэтому число или текст ошибки на каждую половину.
            let mut report = json!({ "channel": Value::Null, "account": Value::Null });
            let mut emotes = Vec::new();
            match &channel {
                Ok(list) => {
                    report["channel"] = json!(list.len());
                    emotes.extend(list.iter().cloned());
                }
                Err(error) => report["channelError"] = json!(error),
            }
            match &user {
                Ok(list) => {
                    report["account"] = json!(list.len());
                    emotes.extend(list.iter().cloned());
                }
                Err(error) => report["error"] = json!(error),
            }
            // Одна строка в журнал: без неё не видно, пришёл ли вообще набор
            // аккаунта и сколько в нём смайлов — с этого начинается разбор
            // «смайл из чужого канала не рисуется».
            let mut line = json!({ "channel": report["channel"].clone() });
            for key in ["account", "channelError", "error"] {
                if !report[key].is_null() {
                    line[key] = report[key].clone();
                }
            }
            log.info("смайлы Twitch", Some(&line));
            {
                let mut slot = report_cache
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                *slot = report;
            }
            if emotes.is_empty() {
                // Сеть или авторизация могли отвалиться — уже собранный список
                // не затираем: смайлы на экране остаются нужными.
                return;
            }
            {
                let mut slot = cache.lock().unwrap_or_else(|error| error.into_inner());
                *slot = emotes.clone();
            }
            // Список нужен сразу: оверлей уже читает чат и до следующего
            // снимка состояния не доживёт — рисуем без смайлов.
            clients.broadcast_text(
                &json!({
                    "type": event_types::CHANNEL_EMOTES,
                    "payload": { "emotes": emotes },
                })
                .to_string(),
            );
        }));
    }

    /// Итог последнего запроса смайлов: `{ channel, account, error?, channelError? }`
    /// или `null`, если запрос ещё не выполнялся. Вместо числа в поле может
    /// лежать текст ошибки только у `channel` — он в `channelError`. Читает
    /// команда `emotes`.
    pub fn twitch_emote_report(&self) -> Value {
        self.twitch_emote_report
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    /// Имена смайлов из последнего удачного списка.
    pub fn twitch_emote_names(&self) -> Vec<String> {
        self.twitch_emotes
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .filter_map(|emote| emote.get("name").and_then(Value::as_str))
            .map(str::to_string)
            .collect()
    }

    /// Забрать наборы значков Twitch (глобальные и канальные) и обновить кэш.
    pub fn refresh_twitch_badges(&self) {
        let config = Arc::clone(&self.config);
        let tokens = twitch_tokens(Arc::clone(&self.config));
        let cache = Arc::clone(&self.twitch_badges);
        std::mem::drop(tauri::async_runtime::spawn(async move {
            if let Some(map) = fetch_twitch_badges(config, tokens).await {
                *cache.lock().unwrap_or_else(|error| error.into_inner()) = map;
            }
        }));
    }

    /// Проставить в кадре чата `badgeImages` по текущему кэшу значков.
    pub fn add_chat_badge_images(&self, message: &mut Value) {
        let map = self
            .twitch_badges
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        twitch_badges::add_badge_images(&map, message);
    }

    /// Очередь алертов — команды панели и пульта правят её напрямую.
    pub fn alert_queue(&self) -> &AlertQueue {
        &self.alert_queue
    }

    /// Включена ли очередь алертов (поле из настроек).
    pub fn queue_enabled(&self) -> bool {
        let config = self.config();
        crate::state::config::alert_queue_config(&config)["enabled"] != Value::Bool(false)
    }

    /// Снимок очереди в форме, которую ждёт панель: снимок плюс `enabled`.
    pub fn queue_snapshot(&self) -> Value {
        let mut snapshot = self.alert_queue.snapshot();
        let enabled = self.queue_enabled();
        if let Value::Object(map) = &mut snapshot {
            map.insert("enabled".to_string(), Value::Bool(enabled));
        }
        snapshot
    }

    /// Правила очереди из текущих настроек.
    pub fn queue_rules(&self) -> Rules {
        let config = self.config();
        rules_from(&config)
    }

    /// Опубликовать алерт: при выключенной очереди — сразу в шину, иначе в
    /// очередь (как `publishAlert` в JS).
    pub fn publish_alert(&self, alert: &Value, meta: &EnqueueMeta) -> EnqueueOutcome {
        let mut prepared = alert.clone();
        if let Value::Object(map) = &mut prepared {
            if map.get("kind").and_then(Value::as_str) == Some("donation")
                && map.get("slotRoll").is_none()
            {
                map.insert("slotRoll".to_string(), crate::alerts::slot_roll());
            }
        }
        let alert = &prepared;
        if !self.queue_enabled() {
            let text = json!({ "type": event_types::ALERT, "payload": alert }).to_string();
            self.clients.broadcast_text(&text);
            broadcast_donation_media(&self.config, &self.clients, alert);
            return EnqueueOutcome {
                accepted: true,
                reason: None,
                merged: false,
                item: None,
            };
        }
        self.alert_queue.enqueue(alert, meta)
    }

    /// Алерт колеса — напрямую, минуя очередь (см. `bus.on("alert")` в `index.js`):
    /// его показ привязан к сцене розыгрыша, которую прячет таймер колеса, и
    /// карточка победителя не должна ждать чужих донатов. `durationMs` берётся из
    /// словаря, если не задан явно (у выбывания — 3000).
    pub fn broadcast_wheel_alert(&self, alert: &Value) {
        let kind = alert.get("kind").and_then(Value::as_str).unwrap_or("");
        let mut payload = alert.clone();
        if let Value::Object(map) = &mut payload {
            let default = json!(crate::protocol::alert_duration_ms(kind).unwrap_or(5000));
            map.entry("durationMs".to_string()).or_insert(default);
        }
        self.broadcast(event_types::ALERT, payload);
        self.flash_wled(kind);
    }

    /// Повторить событие из истории — как `replayEvent` в JS: запись берётся по
    /// `id`, а алерт идёт без фильтра по сумме, в начало очереди и даже на паузе.
    /// Возвращает саму запись (или `null`, если такой нет).
    pub fn replay_event(&self, id: &Value) -> Value {
        let Some(record) = self.database.stream_event_by_id(Some(id)) else {
            return Value::Null;
        };
        let kind = record
            .get("kind")
            .filter(|value| js_truthy(Some(value)))
            .or_else(|| record.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let mut alert = json!({
            "kind": record.get("kind").cloned().or_else(|| record.get("type").cloned()).unwrap_or(Value::Null),
            "user": record.get("username").cloned().unwrap_or(Value::Null),
            "amount": record.get("amount").cloned().unwrap_or(Value::Null),
            "currency": record.get("currency").cloned().unwrap_or(Value::Null),
            "message": record.get("message").cloned().unwrap_or(Value::Null),
            "count": record.get("count").cloned().unwrap_or(Value::Null),
            "tier": record.get("tier").cloned().unwrap_or(Value::Null),
            "months": record.get("months").cloned().unwrap_or(Value::Null),
            "streakMonths": record.get("streak_months").cloned().unwrap_or(Value::Null),
            "resub": record.get("resub").cloned().unwrap_or(Value::Null),
        });
        let duration = crate::protocol::alert_duration_ms(kind).unwrap_or(5000);
        if let Value::Object(map) = &mut alert {
            map.entry("durationMs".to_string())
                .or_insert(Value::from(duration));
        }
        // Ручной повтор: человек нажал кнопку и хочет видеть этот алерт, а не тот,
        // что сейчас в эфире, — поэтому мимо фильтра, в начало и на паузе.
        self.publish_alert(
            &alert,
            &EnqueueMeta {
                force: true,
                ignore_pause: true,
                recovered: false,
                front: true,
            },
        );
        record
    }

    /// Полный сброс базы — как `db.clearAll()` в JS. Приложение после него
    /// перезапускается: рабочая копия раскладки живёт в памяти и без рестарта
    /// вернулась бы в базу при первой же мутации.
    pub fn reset_database(&self) {
        self.database.clear_all();
        self.database.flush_sync();
    }

    /// Восстановить паузу очереди из настроек при старте — `restorePause` в JS.
    pub fn restore_alert_pause(&self) {
        let paused_until = {
            let config = self.config();
            js_number_or_zero(crate::state::config::alert_queue_config(&config).get("pause_until"))
        };
        self.alert_queue.restore_pause(paused_until);
    }

    /// Привести настройки к текущей форме и записать — как конструктор `state.js`,
    /// который нормализует конфиг с диска. Зовётся при запуске приложения.
    pub fn normalize(&mut self) {
        let mut config = self
            .config
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        crate::state::config::normalize_config(&mut config);
        // Код доступа из сети: чужой (правленый руками) считаем отсутствующим и
        // выдаём новый — как `normalizeRemoteToken` в конструкторе `state.js`.
        let normalized = crate::server::access::normalize_remote_token(config.get("remote_token"));
        let token = if normalized.is_empty() {
            crate::server::access::generate_remote_token()
        } else {
            normalized
        };
        config.set("remote_token", Value::from(token));
        // Старую раскладку из настроек переносим в базу один раз — как
        // `_loadLayoutFromDb` + `delete this.config.layout` в конструкторе `state.js`.
        // Иначе `has_timer_widget` и первая команда раскладки читали бы пустую базу
        // до первого `widgets()`, а ключ навсегда остался бы в `config.json`.
        if config.get("layout").is_some() {
            let migrated = crate::state::layout::widgets(&self.database, &config);
            if !migrated.is_empty() {
                self.database.save_widgets(migrated);
            }
            config.remove("layout");
        }
        config.save();
    }

    /// Запомнить фактический порт сервера (после привязки) и адрес пульта.
    pub fn set_port(&self, port: u16) {
        self.port.store(port, Ordering::SeqCst);
        self.refresh_remote_url();
    }

    /// Фактический порт слушателя; пока он не привязан — порт из настроек.
    ///
    /// Единый источник порта: его читают роуты (`/healthz`, OAuth-возврат,
    /// проверка источника) и оболочка окон, чтобы после смены порта на ходу не
    /// осталось ни одной копии старого значения.
    pub fn port(&self) -> u16 {
        self.effective_port()
    }

    /// Адрес этой машины в локальной сети — без порта и кода доступа. По нему
    /// гость подключается к серверу хоста напрямую.
    pub fn lan_host(&self) -> String {
        local_ip()
    }

    /// Адрес пульта для доступа из локальной сети — как `buildRemoteUrl` в JS.
    pub fn remote_url(&self) -> String {
        let cached = self
            .remote_url
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if !cached.is_empty() {
            return cached;
        }
        let url = self.build_remote_url();
        *self
            .remote_url
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = url.clone();
        url
    }

    /// Новый код доступа: старый перестаёт действовать, внешние клиенты
    /// отключаются, а панель получает свежий адрес пульта — как
    /// `rotateRemoteToken` в JS.
    pub fn rotate_access_code(&self) -> Value {
        let token = crate::server::access::generate_remote_token();
        {
            let mut config = self.config();
            config.set("remote_token", Value::from(token));
            config.save();
        }
        self.refresh_remote_url();
        self.clients.remove_external();
        self.logger("server")
            .warn("remote access code rotated", None);
        self.broadcast_state();
        json!({ "ok": true, "remoteUrl": self.remote_url() })
    }

    /// Разослать снимок состояния всем клиентам.
    pub fn broadcast_state(&self) {
        let frame =
            json!({ "type": event_types::STATE, "payload": self.state_snapshot() }).to_string();
        self.clients.broadcast_text(&frame);
    }

    /// Импортировать настройки из чужого файла — как `importConfig` в JS:
    /// известные разделы заменяются, свои ключи остаются.
    pub fn import_config(&self, patch: &Value) {
        {
            let mut config = self.config();
            // Чужой файл может не подойти — свои ключи всё равно остаются.
            let _ = crate::state::config::replace_config(&mut config, &self.database, patch);
        }
        // Новые настройки — новые подключения: иначе службы работали бы со
        // старыми ключами и каналом (как `importConfig` в JS).
        self.restart_twitch_chat();
        self.restart_chat_bot();
        self.restart_twitch_events();
        self.restart_donation_alerts();
        self.restart_donatex();
        self.restart_youtube();
        // Импорт мог принести раскладку с таймером (или убрать его).
        self.sync_longshot_activity();
        self.refresh_wled_status();
        self.broadcast_state();
    }

    /// Слоты резервных копий настроек — для списка «Резервные копии».
    pub fn list_config_backups(&self) -> Vec<Value> {
        let config = self.config();
        crate::storage::integrity::describe_backups(
            config.path(),
            crate::storage::atomic::DEFAULT_BACKUP_SLOTS,
        )
        .into_iter()
        .map(|slot| {
            json!({
                "slot": slot.slot,
                "file": slot.file.to_string_lossy(),
                "name": slot.name,
                "bytes": slot.bytes,
                "mtime": slot.mtime_ms,
                "valid": slot.valid,
                "error": slot.error,
            })
        })
        .collect()
    }

    /// Откатить настройки или базу к резервной копии — команда `backup:restore`.
    ///
    /// База возвращает раскладку/пресеты/сессии из снапшота (история событий и
    /// чата живёт отдельно и не трогается), а настройки проходят через тот же
    /// путь, что импорт: известные разделы заменяются, свои ключи и код доступа
    /// остаются, интеграции переподключаются по новым настройкам.
    pub fn restore_backup(&self, target: &str, slot: usize) -> Value {
        match target {
            "config" => {
                let candidate = {
                    let config = self.config();
                    crate::storage::atomic::backup_path(config.path(), slot)
                };
                match crate::storage::integrity::try_read_json(&candidate) {
                    crate::storage::integrity::JsonRead::Value(mut value) => {
                        // В копии секреты лежат зашифрованными (как и в
                        // config.json), поэтому сначала расшифровываем — иначе на
                        // следующей записи они зашифровались бы второй раз (как
                        // `decryptConfig` в `restoreConfigFromBackup`).
                        {
                            let config = self.config();
                            if let Some(object) = value.as_object_mut() {
                                crate::storage::config_file::open_secrets(object, config.secrets());
                            }
                        }
                        self.import_config(&value);
                        self.logger("server").warn(
                            "config restored from backup",
                            Some(&json!({ "slot": slot })),
                        );
                        json!({ "ok": true, "slot": slot, "target": "config" })
                    }
                    crate::storage::integrity::JsonRead::Missing => {
                        json!({ "ok": false, "error": "резервная копия недоступна" })
                    }
                    crate::storage::integrity::JsonRead::Invalid(error) => {
                        json!({ "ok": false, "error": error })
                    }
                }
            }
            "database" => {
                let result = self.database.restore_from_backup(slot);
                if result["ok"] == Value::Bool(true) {
                    self.logger("server").warn(
                        "database restored from backup",
                        Some(&json!({ "slot": slot })),
                    );
                    // Раскладку и тему панель перерисует по свежим кадрам.
                    self.broadcast(
                        event_types::THEME_UPDATE,
                        self.state_snapshot()["appearance"].clone(),
                    );
                    self.broadcast_state();
                }
                result
            }
            _ => json!({ "ok": false, "error": "неизвестная цель восстановления" }),
        }
    }

    fn refresh_remote_url(&self) {
        let url = self.build_remote_url();
        *self
            .remote_url
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = url;
    }

    fn build_remote_url(&self) -> String {
        format!(
            "http://{}:{}/remote?token={}",
            local_ip(),
            self.effective_port(),
            self.remote_token()
        )
    }

    fn effective_port(&self) -> u16 {
        let port = self.port.load(Ordering::SeqCst);
        if port == 0 {
            self.configured_port().unwrap_or(8710)
        } else {
            port
        }
    }

    /// Открыть сессию стрима при старте — как `startIntegrations`: события
    /// привязываются ко времени сессии, а счёт донатов начинается заново.
    pub fn start_stream_session(&self) {
        if self.session_lock().is_some() {
            return;
        }
        let channel = {
            let config = self.config();
            config
                .get("twitch")
                .and_then(|twitch| twitch.get("channel"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let session = self.database.start_session(&channel);
        *self.session_lock() = Some(session);
        self.runtime().reset_session_donations();
    }

    /// Закрыть сессию стрима (при выходе приложения).
    pub fn end_stream_session(&self) {
        let session = self.session_lock().take();
        if let Some(session) = session {
            self.database
                .end_session(session.get("id").unwrap_or(&Value::Null));
        }
    }

    /// Начало текущей сессии в миллисекундах; 0 — сессии ещё нет.
    fn session_started_at(&self) -> i64 {
        self.session_lock()
            .as_ref()
            .and_then(|session| session.get("startedAt"))
            .map(|value| js_number_or_zero(Some(value)) as i64)
            .unwrap_or(0)
    }

    fn current_session_value(&self) -> Option<Value> {
        self.session_lock().clone()
    }

    fn session_lock(&self) -> std::sync::MutexGuard<'_, Option<Value>> {
        self.current_session
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// Журнал службы: записи уходят в консоль, в панель (`terminal_log`/
    /// `debug_log`) и в суточный файл (если включено файловое логирование).
    pub fn logger(&self, service: &str) -> Logger {
        Logger::new(service, Some(Arc::clone(&self.log_bus)))
    }

    /// Язык интерфейса из базы.
    pub fn language(&self) -> &'static str {
        self.database.language()
    }

    pub fn save_language(&self, language: &str) -> &'static str {
        self.database.save_language(language)
    }

    /// Выполнить свою команду OBS по id — как `runObsCommand` в JS.
    ///
    /// Команда берётся из настроек (`obs.customCommands`), запрос уходит в OBS
    /// WebSocket; ответ не ждём — ошибку пишем в журнал.
    pub fn run_obs_command(&self, id: Value) -> bool {
        let id = id.as_str().unwrap_or_default().to_string();
        let command = {
            let config = self.config();
            config
                .get("obs")
                .and_then(|obs| obs.get("customCommands"))
                .and_then(Value::as_array)
                .and_then(|list| {
                    list.iter()
                        .find(|cmd| cmd.get("id").and_then(Value::as_str) == Some(id.as_str()))
                        .cloned()
                })
        };
        let Some(command) = command else {
            self.logger("server").warn(
                "OBS command skipped (unknown command)",
                Some(&json!({ "id": id })),
            );
            return false;
        };
        let request_type = command
            .get("requestType")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        if request_type.is_empty() {
            self.logger("server").warn(
                "OBS command skipped (empty requestType)",
                Some(&json!({ "id": id })),
            );
            return false;
        }
        let obs = self.obs();
        if !obs.is_connected() {
            self.logger("server").warn(
                "OBS command skipped (OBS not connected)",
                Some(&json!({ "id": id })),
            );
            return false;
        }
        let request_data = command
            .get("requestData")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let logger = self.logger("server");
        std::mem::drop(tauri::async_runtime::spawn(async move {
            if let Err(message) = obs.request(&request_type, &request_data).await {
                logger.warn(
                    "OBS raw command failed",
                    Some(&json!({ "id": id, "requestType": request_type, "message": message })),
                );
            }
        }));
        true
    }

    /// Запомнить цель перехода после заставки (`None` — перехода нет).
    pub fn set_pending_video(&self, target: Option<Value>) {
        *self
            .pending_video
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = target;
    }

    /// Текущая цель перехода после заставки.
    pub fn pending_video(&self) -> Option<Value> {
        self.pending_video
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    /// Забрать цель перехода: после конца заставки она больше не нужна.
    pub fn take_pending_video(&self) -> Option<Value> {
        self.pending_video
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
    }

    /// Текущий трек страницы DonateX: его отдаём оверлею, который подключился
    /// заново (перезагрузка источника в OBS), чтобы карточка не пустовала.
    pub fn donatex_music_now(&self) -> Option<Value> {
        self.donatex_music_now
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    /// Текущий Hype Train для виджета и снимка состояния; `None` — поезда нет.
    pub fn hype_train(&self) -> Option<Value> {
        self.hype_train
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn clear_donatex_music_now(&self) {
        *self
            .donatex_music_now
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = None;
    }

    /// Провести событие по шине, как `bus.emit(...)` в JS: алерт, звук, камера,
    /// озвучка награды — всё уходит в те же обработчики.
    pub fn emit_bus(&self, event: Value) {
        (self.integration_emit())(event);
    }

    /// Прогнать действия правила награды канала — тестовая кнопка у правила
    /// (`cmd_test_twitch_reward`), как `triggerRewardActions` в JS.
    ///
    /// `false` — правила с таким `id` нет; причина уходит в журнал.
    pub fn test_twitch_reward(&self, id: &str) -> bool {
        let rule = {
            let config = self.config();
            let rewards = config.get("twitchRewards").cloned().unwrap_or(Value::Null);
            rewards.as_array().and_then(|list| {
                list.iter()
                    .find(|rule| rule.get("id").and_then(Value::as_str) == Some(id))
                    .cloned()
            })
        };
        let Some(rule) = rule else {
            self.logger("server").warn(
                "reward test skipped (unknown rule)",
                Some(&json!({ "id": id })),
            );
            return false;
        };
        let reward_id = rule.get("rewardId").cloned().unwrap_or(Value::Null);
        let reward_title = rule.get("rewardTitle").cloned().unwrap_or(Value::Null);
        self.run_reward_actions(&reward_id, &reward_title, "Тест", "")
    }

    /// Прогнать действия правила награды: алерт, озвучка, сцена.
    ///
    /// `true` — правило нашлось (как `triggerRewardActions` в JS), даже если у
    /// него нет ни одного действия.
    pub fn run_reward_actions(
        &self,
        reward_id: &Value,
        reward_title: &Value,
        user: &str,
        user_input: &str,
    ) -> bool {
        let config_value = {
            let config = self.config();
            Value::Object(config.value().clone())
        };
        let rewards = config_value
            .get("twitchRewards")
            .cloned()
            .unwrap_or(Value::Null);
        if crate::integrations::twitch_eventsub::find_reward_rule(&rewards, reward_id, reward_title)
            .is_none()
        {
            return false;
        }
        for event in crate::integrations::twitch_eventsub::reward_actions(
            &config_value,
            reward_id,
            reward_title,
            user,
            user_input,
        ) {
            self.emit_bus(event);
        }
        true
    }

    /// Код доступа из сети (пустой, если не задан).
    pub fn remote_token(&self) -> String {
        self.config()
            .get("remote_token")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }

    /// Базовая валюта итогов: в ней показываются счёт стрима и панель.
    /// По умолчанию рубль; пустая или мусорная настройка даёт его же.
    pub fn base_currency(&self) -> String {
        let config = self.config();
        crate::state::currency_code(config.get("base_currency").unwrap_or(&Value::Null))
    }

    /// Счёт стрима для панели и оверлея: итог в базовой валюте по курсам и
    /// суммы, которые пересчитать не удалось.
    pub fn session_stats(&self) -> Value {
        let base = self.base_currency();
        let session = self.runtime().session_donations();
        let rates = Arc::clone(&self.rates);
        crate::state::runtime::session_payload(&session, &base, |amount, from, to| {
            crate::integrations::exchange_rates::convert(&rates, amount, from, to)
        })
    }

    /// Снимок состояния для клиентов шины.
    pub fn state_snapshot(&self) -> Value {
        // Замки настроек и рантайма берём на время сборки и отпускаем до
        // очереди: она читает настройки сама, а `Mutex` здесь не реентерабельный.
        let session_started_at = self.session_started_at();
        let mut snapshot = {
            let config = self.config();
            let runtime = self.runtime();
            snapshot::snapshot(&config, &self.database, &runtime)
        };
        if let Value::Object(map) = &mut snapshot {
            // Адрес пульта — рядом с кодом доступа: панель показывает его целиком.
            map.insert("remoteUrl".to_string(), Value::from(self.remote_url()));
            map.insert("alertQueue".to_string(), self.queue_snapshot());
            // Начало текущей сессии — граница «только этот стрим» (0 — нет сессии).
            map.insert(
                "sessionStartedAt".to_string(),
                Value::from(session_started_at),
            );
            // Режим редактирования HUD — не настройка, а живое состояние рантайма.
            map.insert("hudEditMode".to_string(), Value::Bool(self.hud_edit_mode()));
            // Счёт стрима с итогом в базовой валюте: суммы по валютам сами по
            // себе панели недостаточно — ей нужен один итог.
            map.insert("sessionDonations".to_string(), self.session_stats());
            // Hype Train едет прямо сейчас: оверлей, перезагрузившийся в OBS,
            // сразу рисует поезд, а не ждёт следующего вклада.
            map.insert(
                "hypeTrain".to_string(),
                self.hype_train().unwrap_or(Value::Null),
            );
            // Сведения об устройстве WLED: лента или матрица и её размеры — панель
            // показывает их в карточке интеграции.
            map.insert(
                "wledDevices".to_string(),
                self.wled_devices
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .clone(),
            );
            // Устройства WLED, временно отданные пользователю: панель показывает,
            // что управление OSE приостановлено, и даёт его вернуть.
            map.insert(
                "wledPaused".to_string(),
                json!({
                    "strip": self.wled.is_paused(),
                    "matrix": self.wled_matrix.is_paused(),
                    "goal": self.wled_goal.is_paused(),
                }),
            );
            // Родные смайлы канала: оверлей открывает их по имени, а в анонимном
            // чате их нет — список приходит только от нас.
            map.insert(
                "twitchEmotes".to_string(),
                self.twitch_emotes
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .clone()
                    .into(),
            );
            // Имена сцен подключённой OBS — подсказки в полях маппинга. Без
            // них имена вписывают руками и промахиваются регистром.
            if let Some(Value::Object(obs)) = map.get_mut("obs") {
                obs.insert("scenes".to_string(), json!(self.obs.scenes()));
            }
        }
        snapshot
    }

    pub fn recovery_events(&self) -> &[RecoveryEvent] {
        &self.recovery_events
    }

    /// Замечания о нечитаемых секретах — для стартового диалога (как
    /// `getSecretIssues` в `main.js`). Самих секретов в них нет, только метки.
    pub fn secret_issues(&self) -> Vec<crate::storage::secrets::IssueNote> {
        self.config().secrets().issues()
    }

    /// Забыть замечания после того, как пользователь их увидел.
    pub fn clear_secret_issues(&self) {
        self.config().secrets().clear_issues();
    }

    /// Порт из настроек; `None` — мусор или поля нет, умолчание решает вызывающий.
    pub fn configured_port(&self) -> Option<u16> {
        configured_port(self.config().value())
    }

    /// Короткий отчёт о состоянии — то, что отдаёт `/healthz`.
    pub fn health_report(&self, port: u16, listening: bool) -> Value {
        health::build_health_report(&self.health_context(port, listening))
    }

    /// Полный отчёт для поддержки как документ.
    pub fn support_bundle(&self, port: u16, listening: bool) -> Value {
        // Настройки берём под замком один раз: два `self.config()` в одном
        // выражении заклинили бы поток на нереентерабельном `Mutex`.
        let (config, config_path) = {
            let config = self.config();
            (Value::Object(config.value().clone()), config.path().clone())
        };
        support_bundle::build_support_bundle(&SupportBundleInput {
            app_name: Some(self.app_name.clone()),
            version: self.version.clone(),
            config_dir: Some(self.storage.config_dir().to_path_buf()),
            logs_dir: Some(self.storage.logs_dir()),
            // Адрес пульта в отчёте нужен (как `remoteUrl` в JS): по нему видно,
            // на каком адресе ждут пульт. Код доступа в нём замаскирует
            // `sanitize`, а настройки к этому моменту уже скопированы —
            // повторный захват замка безопасен.
            remote_url: Some(self.remote_url()),
            config,
            layout: Value::Array(self.database.widgets()),
            health: self.health_context(port, listening),
            audit: self.audit.recent(Some(AUDIT_TAIL)),
            longrun: Some(self.longrun.snapshot()),
            recovery_events: self.recovery_events.clone(),
            // Бэкапы смотрим у обоих файлов состояния — по ним видно, к чему
            // пользователь может откатиться.
            backup_sources: vec![config_path, self.database.path().to_path_buf()],
            ..Default::default()
        })
    }

    /// Тот же отчёт текстом — то, что отдаёт `/support-bundle` и диалог сохранения.
    pub fn support_bundle_text(&self, port: u16, listening: bool) -> String {
        support_bundle::render_support_bundle(&self.support_bundle(port, listening))
    }

    /// Всё, что нужно обоим отчётам: собирается в одном месте, чтобы `/healthz` и
    /// отчёт для поддержки не разъехались.
    fn health_context(&self, port: u16, listening: bool) -> HealthContext {
        let perf = self
            .perf
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .snapshot();
        let runtime = self.runtime();
        let (clients, by_role) = self.clients.counts();
        let mut security = self.access.snapshot();
        if let Some(object) = security.as_object_mut() {
            object.insert("audit".to_string(), self.audit.counters());
        }

        HealthContext {
            app_name: Some(self.app_name.clone()),
            version: self.version.clone(),
            mode: Some("tauri".to_string()),
            // `max(0)` на случай перевода часов назад считает `health`.
            uptime_sec: Some(
                (chrono::Utc::now().timestamp_millis() - self.started_at_ms) as f64 / 1000.0,
            ),
            port: Some(port),
            listening: Some(listening),
            ws_clients: Some(clients as u64),
            ws_by_role: Some(by_role),
            // Сессия стрима: её начало — граница «этого стрима» в отчёте.
            session: self.current_session_value().map(|session| {
                json!({
                    "id": session.get("id").cloned().unwrap_or(Value::Null),
                    "channel": session.get("channel").cloned().unwrap_or(Value::Null),
                    "startedAt": session.get("startedAt").cloned().unwrap_or(Value::Null),
                })
            }),
            integrations: Some(
                runtime
                    .connection_status()
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
            ),
            storage: Some(self.database.storage_stats()),
            writes: Some(self.database.write_stats()),
            perf: Some(PerfStats::from(perf)),
            longrun: Some(self.longrun.snapshot()),
            security: Some(security),
        }
    }
}

/// Порт из настроек.
///
/// Правило то же, что у `readPort`: числом считается только число — строка
/// `"1234"` и значение вне `u16` портом не являются.
pub fn configured_port(config: &Map<String, Value>) -> Option<u16> {
    u16::try_from(config.get("port")?.as_u64()?).ok()
}

/// Локальный адрес в сети для адреса пульта.
///
/// Как `buildRemoteUrl` в JS, перебираем сетевые интерфейсы
/// (`os.networkInterfaces`) и выбираем адрес домашней сети: маршрут по умолчанию
/// может указывать на VPN или туннель, и телефон в той же сети такой адрес не
/// откроет. Если приватного адреса нет, остаётся адрес маршрута по умолчанию, а
/// затем `127.0.0.1`.
fn local_ip() -> String {
    if let Some(ip) = best_lan_ip() {
        return ip.to_string();
    }
    if let Some(ip) = default_route_ip() {
        return ip.to_string();
    }
    "127.0.0.1".to_string()
}

/// Лучший адрес домашней сети среди интерфейсов машины.
fn best_lan_ip() -> Option<Ipv4Addr> {
    let interfaces = if_addrs::get_if_addrs().ok()?;
    let addresses: Vec<(String, Ipv4Addr)> = interfaces
        .into_iter()
        .filter_map(|interface| match interface.addr {
            if_addrs::IfAddr::V4(v4) => Some((interface.name, v4.ip)),
            if_addrs::IfAddr::V6(_) => None,
        })
        .collect();
    select_lan_ip(&addresses)
}

/// Выбрать адрес домашней сети из пар «интерфейс, IPv4-адрес».
///
/// Отдельно от [`best_lan_ip`], чтобы порядок предпочтений можно было проверить
/// без реальных интерфейсов машины.
fn select_lan_ip(interfaces: &[(String, Ipv4Addr)]) -> Option<Ipv4Addr> {
    interfaces
        .iter()
        .filter(|(_, ip)| ip.is_private())
        .min_by_key(|(name, ip)| candidate_key(name, *ip))
        .map(|(_, ip)| *ip)
}

/// Ключ приоритета адреса: чем меньше, тем раньше берётся интерфейс.
///
/// Виртуальный адаптер (VPN, туннель, Hyper-V, WSL, Docker) уводит телефон в
/// чужую сеть, поэтому он всегда в конце — даже с привычным `192.168.*`. Дальше
/// идёт «обычность» адреса для дома: `192.168.*` встречается чаще всего,
/// за ним `10.*` и `172.16–31.*`; сам адрес замыкает ключ, чтобы при равных
/// условиях выбор не зависел от порядка интерфейсов.
fn candidate_key(interface: &str, ip: Ipv4Addr) -> (u8, u8, Ipv4Addr) {
    let virtual_adapter = u8::from(looks_virtual(interface));
    let range = match ip.octets() {
        [192, 168, ..] => 0,
        [10, ..] => 1,
        [172, second, ..] if (16..=31).contains(&second) => 2,
        _ => 3,
    };
    (virtual_adapter, range, ip)
}

/// Похоже ли имя интерфейса на виртуальный адаптер.
fn looks_virtual(interface: &str) -> bool {
    const MARKERS: [&str; 16] = [
        "vpn",
        "tun",
        "tap",
        "wireguard",
        "wg",
        "utun",
        "hyper-v",
        "vethernet",
        "vmware",
        "virtualbox",
        "vbox",
        "docker",
        "wsl",
        "tailscale",
        "zerotier",
        "openvpn",
    ];
    let name = interface.to_ascii_lowercase();
    MARKERS.iter().any(|marker| name.contains(marker))
}

/// Адрес маршрута по умолчанию — запасной вариант, когда приватных адресов нет.
fn default_route_ip() -> Option<IpAddr> {
    use std::net::UdpSocket;
    // Ничего не отправляется: `connect` на UDP только выбирает маршрут и адрес.
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    if ip.is_loopback() || ip.is_unspecified() {
        return None;
    }
    Some(ip)
}

/// Запустить фоновую задачу в рантайме Tauri — тот же способ, что у сервера.
/// `JoinHandle` не нужен: остановкой управляет [`TwitchChatControl`].
fn spawn_task() -> SpawnFn {
    Arc::new(|task| {
        std::mem::drop(tauri::async_runtime::spawn(task));
    })
}

/// External token DonateX из настроек — читается при каждом подключении.
fn donatex_token(config: Arc<Mutex<ConfigFile>>) -> Arc<dyn Fn() -> String + Send + Sync> {
    Arc::new(move || {
        config
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get("donatex")
            .and_then(|service| service.get("externalToken"))
            .map(crate::state::js_string)
            .unwrap_or_default()
    })
}

/// Обновлятель токенов Twitch: один на интеграцию, как `createTokenRefresher` в JS.
fn twitch_tokens(config: Arc<Mutex<ConfigFile>>) -> Tokens {
    let get_config = {
        let config = Arc::clone(&config);
        Arc::new(move || {
            config
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .get("twitch")
                .cloned()
                .unwrap_or(Value::Null)
        })
    };
    let save_tokens = {
        let config = Arc::clone(&config);
        Arc::new(move |body: &Value, expires_at: i64| {
            let mut config = config.lock().unwrap_or_else(|error| error.into_inner());
            let twitch = config.get("twitch").cloned().unwrap_or(Value::Null);
            let refresh = match body.get("refresh_token") {
                Some(value) if js_truthy(Some(value)) => value.clone(),
                _ => twitch.get("refreshToken").cloned().unwrap_or(Value::Null),
            };
            crate::state::config::save_twitch_tokens(
                &mut config,
                &json!({
                    "userAccessToken": body.get("access_token").cloned().unwrap_or(Value::Null),
                    "refreshToken": refresh,
                    "broadcasterId": twitch.get("broadcasterId").cloned().unwrap_or(Value::Null),
                    "expiresAt": expires_at,
                }),
            );
        })
    };

    let refresher = Arc::new(TokenRefresher::new(TokenRefresherConfig {
        token_url: TOKEN_URL.to_string(),
        label: "twitch".to_string(),
        access_token_key: "userAccessToken".to_string(),
        get_config,
        build_params: Arc::new(|twitch: &Value| token_refresh::refresh_params(twitch, &[])),
        save_tokens,
        post_form: Arc::new(|url: &str, fields: &[(String, String)]| http::form_post(url, fields)),
        now: None,
        log: None,
    }));

    let ensure = {
        let refresher = Arc::clone(&refresher);
        let closure: Arc<dyn Fn() -> TokenFuture + Send + Sync> = Arc::new(move || {
            let refresher = Arc::clone(&refresher);
            Box::pin(async move { refresher.ensure_access_token().await })
        });
        closure
    };
    let refresh = {
        let refresher = Arc::clone(&refresher);
        let closure: Arc<dyn Fn() -> TokenFuture + Send + Sync> = Arc::new(move || {
            let refresher = Arc::clone(&refresher);
            Box::pin(async move { refresher.refresh_access_token().await })
        });
        closure
    };
    Tokens { ensure, refresh }
}

/// Отправка в чат и модерация через Helix: настоящий `PostFn` плюс обновлятель
/// токенов поверх того же HTTP (без сети в тестах — там `ChatSender` собран
/// вручную).
fn build_chat_sender(config: Arc<Mutex<ConfigFile>>) -> ChatSender {
    let post = http::helix_post(Arc::clone(&config));
    ChatSender::new(
        post,
        twitch_tokens(config),
        ChatRateLimiter::new(CHAT_SEND_INTERVAL_MS),
    )
    .with_sleep(Arc::new(|ms| {
        Box::pin(tokio::time::sleep(Duration::from_millis(ms.max(0) as u64)))
    }))
    .with_clock(Arc::new(|| chrono::Utc::now().timestamp_millis()))
}

/// Подписка EventSub через Helix: по запросу на подписку, с повтором после `401`
/// (как `subscribeWithRetry` в JS).
fn build_eventsub_subscribe(
    config: Arc<Mutex<ConfigFile>>,
    tokens: Tokens,
) -> crate::integrations::twitch_eventsub_control::SubscribeFn {
    let post = http::helix_post(Arc::clone(&config));
    Arc::new(move |session_id: String| {
        let config = Arc::clone(&config);
        let tokens = tokens.clone();
        let post = Arc::clone(&post);
        Box::pin(async move {
            let broadcaster_id = {
                let config = config.lock().unwrap_or_else(|error| error.into_inner());
                config
                    .get("twitch")
                    .and_then(|twitch| twitch.get("broadcasterId"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            if broadcaster_id.is_empty() {
                return Err("no broadcasterId".to_string());
            }
            let mut token = (tokens.ensure)().await?;
            let subscriptions =
                crate::integrations::twitch_eventsub::subscriptions(&broadcaster_id);
            for subscription in &subscriptions {
                let body = json!({
                    "type": subscription["type"],
                    "version": subscription["version"],
                    "condition": subscription["condition"],
                    "transport": { "method": "websocket", "session_id": session_id },
                });
                let mut outcome = post(SUBSCRIBE_URL, &token, &body).await;
                if outcome.network_error.is_some() {
                    return Err("network".to_string());
                }
                if outcome.status == 401 {
                    token = (tokens.refresh)().await?;
                    outcome = post(SUBSCRIBE_URL, &token, &body).await;
                }
                if !(200..300).contains(&outcome.status) {
                    return Err(format!("subscribe {}", outcome.status));
                }
            }
            Ok(())
        })
    })
}

/// База Helix — как `https://api.twitch.tv/helix` в JS.
const HELIX_API: &str = "https://api.twitch.tv/helix";

/// Адреса наборов значков: глобальные — `/chat/badges/global`, канальные —
/// `/chat/badges` с `broadcaster_id`. Без параметра канальный адрес отвечает
/// 400, поэтому перепутать их — значит остаться без картинок значков вовсе.
fn badge_urls(broadcaster_id: &str) -> (String, Option<String>) {
    let global = format!("{HELIX_API}/chat/badges/global");
    let channel = (!broadcaster_id.is_empty())
        .then(|| format!("{HELIX_API}/chat/badges?broadcaster_id={broadcaster_id}"));
    (global, channel)
}

/// Наборы значков Twitch через Helix: сначала глобальные, затем канальные.
///
/// `None` — забирать нечего (нет клиента или токена) либо сеть подвела: кэш
/// остаётся прежним, а чат рисует буквы вместо картинок.
async fn fetch_twitch_badges(config: Arc<Mutex<ConfigFile>>, tokens: Tokens) -> Option<BadgeMap> {
    let (client_id, broadcaster_id) = {
        let config = config.lock().unwrap_or_else(|error| error.into_inner());
        let twitch = config.get("twitch").cloned().unwrap_or(Value::Null);
        let text = |key: &str| {
            twitch
                .get(key)
                .map(crate::state::js_string)
                .unwrap_or_default()
        };
        (text("clientId"), text("broadcasterId"))
    };
    if client_id.is_empty() {
        return None;
    }
    let Ok(token) = (tokens.ensure)().await else {
        return None;
    };

    let (global_url, channel_url) = badge_urls(&broadcaster_id);

    let (status, body) = http::helix_get(global_url, client_id.clone(), token.clone()).await;
    if !(200..300).contains(&status) {
        return None;
    }
    let mut map = twitch_badges::parse_badge_sets(&body);

    if let Some(channel_url) = channel_url {
        let (status, body) = http::helix_get(channel_url, client_id, token).await;
        if (200..300).contains(&status) {
            twitch_badges::merge_badges(&mut map, twitch_badges::parse_badge_sets(&body));
        }
    }
    Some(map)
}

/// Начальные счётчики фолловеров/подписчиков после подписки — как
/// `fetchInitialStats` в `twitch-eventsub.js`. Возвращает снимок или `None`,
/// если счётчики получить не удалось.
fn build_initial_stats(config: Arc<Mutex<ConfigFile>>, tokens: Tokens) -> StatsFn {
    Arc::new(move || {
        let config = Arc::clone(&config);
        let tokens = tokens.clone();
        Box::pin(async move {
            let (client_id, broadcaster_id) = {
                let config = config.lock().unwrap_or_else(|error| error.into_inner());
                let twitch = config.get("twitch").cloned().unwrap_or(Value::Null);
                let text = |key: &str| {
                    twitch
                        .get(key)
                        .map(crate::state::js_string)
                        .unwrap_or_default()
                };
                (text("clientId"), text("broadcasterId"))
            };
            if client_id.is_empty() || broadcaster_id.is_empty() {
                return None;
            }
            let Ok(token) = (tokens.ensure)().await else {
                return None;
            };
            let mut snapshot = Map::new();
            let followers = http::helix_get(
                format!("{HELIX_API}/channels/followers?broadcaster_id={broadcaster_id}&first=1"),
                client_id.clone(),
                token.clone(),
            )
            .await;
            if (200..300).contains(&followers.0) {
                if let Some(total) = followers.1.get("total") {
                    snapshot.insert("followerCount".to_string(), total.clone());
                }
            }
            let subscribers = http::helix_get(
                format!("{HELIX_API}/subscriptions?broadcaster_id={broadcaster_id}&first=1"),
                client_id,
                token,
            )
            .await;
            if (200..300).contains(&subscribers.0) {
                if let Some(total) = subscribers.1.get("total") {
                    snapshot.insert("subscriberCount".to_string(), total.clone());
                }
            }
            if snapshot.is_empty() {
                None
            } else {
                Some(Value::Object(snapshot))
            }
        })
    })
}

/// Обновлятель токенов DonationAlerts: как у Twitch, но параметры обмена
/// включают `redirect_uri`, а токены сохраняются в свой раздел настроек.
fn donation_alerts_tokens(config: Arc<Mutex<ConfigFile>>, port: u16) -> Tokens {
    let get_config = {
        let config = Arc::clone(&config);
        Arc::new(move || {
            config
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .get("donationAlerts")
                .cloned()
                .unwrap_or(Value::Null)
        })
    };
    let save_tokens = {
        let config = Arc::clone(&config);
        Arc::new(move |body: &Value, expires_at: i64| {
            let mut config = config.lock().unwrap_or_else(|error| error.into_inner());
            let service = config.get("donationAlerts").cloned().unwrap_or(Value::Null);
            let refresh = match body.get("refresh_token") {
                Some(value) if js_truthy(Some(value)) => value.clone(),
                _ => service.get("refreshToken").cloned().unwrap_or(Value::Null),
            };
            let user_id = match body.get("user_id") {
                Some(value) if js_truthy(Some(value)) => value.clone(),
                _ => service.get("userId").cloned().unwrap_or(Value::Null),
            };
            crate::state::config::save_donation_alerts_tokens(
                &mut config,
                &json!({
                    "accessToken": body.get("access_token").cloned().unwrap_or(Value::Null),
                    "refreshToken": refresh,
                    "userId": user_id,
                    "expiresAt": expires_at,
                }),
            );
        })
    };

    let refresher = Arc::new(TokenRefresher::new(TokenRefresherConfig {
        token_url: DA_OAUTH_URL.to_string(),
        label: "donationalerts".to_string(),
        access_token_key: "accessToken".to_string(),
        get_config,
        // `scope` не отправляем: по RFC 6749 §6 отсутствие означает «тот же набор
        // прав», иначе у старых авторизаций обновление падало бы на `invalid_scope`.
        build_params: Arc::new(move |service: &Value| {
            let mut params = token_refresh::refresh_params(service, &[]);
            params.push((
                "redirect_uri".to_string(),
                format!("http://localhost:{port}/oauth/donationalerts/callback"),
            ));
            params
        }),
        save_tokens,
        post_form: Arc::new(|url: &str, fields: &[(String, String)]| http::form_post(url, fields)),
        now: None,
        log: None,
    }));

    let ensure = {
        let refresher = Arc::clone(&refresher);
        let closure: Arc<dyn Fn() -> TokenFuture + Send + Sync> = Arc::new(move || {
            let refresher = Arc::clone(&refresher);
            Box::pin(async move { refresher.ensure_access_token().await })
        });
        closure
    };
    let refresh = {
        let refresher = Arc::clone(&refresher);
        let closure: Arc<dyn Fn() -> TokenFuture + Send + Sync> = Arc::new(move || {
            let refresher = Arc::clone(&refresher);
            Box::pin(async move { refresher.refresh_access_token().await })
        });
        closure
    };
    Tokens { ensure, refresh }
}

/// Обновлятель токенов YouTube: как у остальных служб, но токены — в разделе
/// `youtube` (`accessToken`/`refreshToken`/`expiresAt`).
fn youtube_tokens(config: Arc<Mutex<ConfigFile>>) -> Tokens {
    let get_config = {
        let config = Arc::clone(&config);
        Arc::new(move || {
            config
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .get("youtube")
                .cloned()
                .unwrap_or(Value::Null)
        })
    };
    let save_tokens = {
        let config = Arc::clone(&config);
        Arc::new(move |body: &Value, expires_at: i64| {
            let mut config = config.lock().unwrap_or_else(|error| error.into_inner());
            let service = config.get("youtube").cloned().unwrap_or(Value::Null);
            let refresh = match body.get("refresh_token") {
                Some(value) if js_truthy(Some(value)) => value.clone(),
                _ => service.get("refreshToken").cloned().unwrap_or(Value::Null),
            };
            crate::state::config::save_youtube_tokens(
                &mut config,
                &json!({
                    "accessToken": body.get("access_token").cloned().unwrap_or(Value::Null),
                    "refreshToken": refresh,
                    "expiresAt": expires_at,
                }),
            );
        })
    };

    let refresher = Arc::new(TokenRefresher::new(TokenRefresherConfig {
        token_url: YOUTUBE_TOKEN_URL.to_string(),
        label: "youtube".to_string(),
        access_token_key: "accessToken".to_string(),
        get_config,
        build_params: Arc::new(|service: &Value| token_refresh::refresh_params(service, &[])),
        save_tokens,
        post_form: Arc::new(|url: &str, fields: &[(String, String)]| http::form_post(url, fields)),
        now: None,
        log: None,
    }));

    let ensure = {
        let refresher = Arc::clone(&refresher);
        let closure: Arc<dyn Fn() -> TokenFuture + Send + Sync> = Arc::new(move || {
            let refresher = Arc::clone(&refresher);
            Box::pin(async move { refresher.ensure_access_token().await })
        });
        closure
    };
    let refresh = {
        let refresher = Arc::clone(&refresher);
        let closure: Arc<dyn Fn() -> TokenFuture + Send + Sync> = Arc::new(move || {
            let refresher = Arc::clone(&refresher);
            Box::pin(async move { refresher.refresh_access_token().await })
        });
        closure
    };
    Tokens { ensure, refresh }
}

/// OAuth-данные сокета: `GET /api/v1/user/oauth` (с повтором после `401`).
fn build_da_oauth(tokens: Tokens) -> OauthFn {
    Arc::new(move |access: String| {
        let tokens = tokens.clone();
        Box::pin(async move {
            let mut token = access;
            let (mut status, mut body) =
                http::bearer_get(DA_USER_URL.to_string(), token.clone()).await;
            if status == 401 {
                token = (tokens.refresh)().await?;
                (status, body) = http::bearer_get(DA_USER_URL.to_string(), token).await;
            }
            if !(200..300).contains(&status) {
                return Err(format!("user/oauth: {status}"));
            }
            parse_user_oauth(&body)
        })
    })
}

/// HTTP-подписка Centrifugo: `POST /api/v1/centrifuge/subscribe` (повтор после `401`).
fn build_da_subscribe(tokens: Tokens) -> DaSubscribeFn {
    Arc::new(
        move |channels: Vec<String>, client: String, access: String| {
            let tokens = tokens.clone();
            Box::pin(async move {
                let mut token = access;
                let payload = json!({ "channels": channels, "client": client });
                let (mut status, mut body) =
                    http::bearer_post(DA_SUBSCRIBE_URL.to_string(), token.clone(), payload.clone())
                        .await;
                if status == 401 {
                    token = (tokens.refresh)().await?;
                    (status, body) =
                        http::bearer_post(DA_SUBSCRIBE_URL.to_string(), token, payload).await;
                }
                if !(200..300).contains(&status) {
                    return Err(format!("subscribe: {status}"));
                }
                Ok(body
                    .get("channels")
                    .or_else(|| body.get("data").and_then(|data| data.get("channels")))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default())
            })
        },
    )
}

/// Разобрать `user/oauth`: идентификатор пользователя и токен подключения.
fn parse_user_oauth(body: &Value) -> Result<Oauth, String> {
    let user = body.get("data").unwrap_or(body);
    let Some(user_id) = user.get("id").filter(|id| !id.is_null()) else {
        return Err("user/oauth response is missing user.id".to_string());
    };
    let connection_token = user
        .get("socket_connection_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    if connection_token.is_empty() {
        return Err("user/oauth response has no valid socket_connection_token".to_string());
    }
    Ok(Oauth {
        user_id: crate::state::js_string(user_id),
        connection_token,
    })
}

/// Обработчики событий шины, которые в `index.js` висят на `bus.on(...)`.
///
/// Делаем то, что уже есть в порте: алерты, счётчики фолловеров/подписчиков,
/// саундборд, озвучка награды, запросы камеры и сцены (уходят в OBS через
/// [`ObsClient`], как `setCameraAngle`/`setCameraFilter`/`SCENE_SET` в JS).
/// То, чем пользуются обработчики шины: собранные под `Arc` части состояния и два
/// внешних обработчика (смена сцены по награде, нативное уведомление).
struct BusContext {
    config: Arc<Mutex<ConfigFile>>,
    runtime: Arc<Mutex<Runtime>>,
    queue: Arc<AlertQueue>,
    clients: Arc<ClientRegistry>,
    obs: Arc<ObsClient>,
    wled: WledHandle,
    wled_matrix: WledHandle,
    wled_goal: WledHandle,
    database: Arc<Database>,
    chat_bot: Arc<ChatBot>,
    remote_scene: Arc<OnceLock<RemoteSceneFn>>,
    notifier: Arc<OnceLock<NotifyFn>>,
    rates: crate::integrations::exchange_rates::Shared,
    /// Текущий Hype Train — под `Arc`: шина правит его из фоновой задачи EventSub,
    /// а снимок читает при подключении оверлея.
    hype_train: Arc<Mutex<Option<Value>>>,
}

/// Роль устройства WLED: рабочая лента, матрица или лента шкалы цели.
#[derive(Clone, Copy)]
enum WledRole {
    Strip,
    Matrix,
    Goal,
}

/// Статусы трёх устройств WLED и общий статус службы. `None` у роли — её адрес
/// не задан; общий статус считается по настроенным устройствам.
#[derive(Default)]
struct WledStatuses {
    strip: Option<String>,
    matrix: Option<String>,
    goal: Option<String>,
    last: Option<String>,
}

/// Адреса, которые работники WLED уже забрали под управление.
#[derive(Default, PartialEq)]
struct WledBases {
    strip: Option<String>,
    matrix: Option<String>,
    goal: Option<String>,
}

/// Куда относится ручное вкл/выкл или пауза: лента, матрица, лента цели
/// или все сразу.
fn normalize_wled_target(target: &str) -> &'static str {
    match target.trim().to_ascii_lowercase().as_str() {
        "strip" => "strip",
        "matrix" => "matrix",
        "goal" => "goal",
        _ => "all",
    }
}

fn combined_wled_status(statuses: &WledStatuses) -> &'static str {
    let configured: Vec<&str> = [
        statuses.strip.as_deref(),
        statuses.matrix.as_deref(),
        statuses.goal.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect();
    if configured.is_empty() {
        return "not_configured";
    }
    if configured.contains(&"connecting") {
        return "connecting";
    }
    if configured.contains(&"error") {
        return "error";
    }
    "connected"
}

/// Отправить общий статус службы, если он изменился.
fn publish_wled_status(
    statuses: &Arc<Mutex<WledStatuses>>,
    runtime: &Arc<Mutex<Runtime>>,
    clients: &Arc<ClientRegistry>,
    status: &str,
) {
    let changed = {
        let mut guard = statuses.lock().unwrap_or_else(|error| error.into_inner());
        let changed = guard.last.as_deref() != Some(status);
        if changed {
            guard.last = Some(status.to_string());
        }
        changed
    };
    if changed {
        emit_connection_status(runtime, clients, "wled", status);
    }
}

/// Обновить статус одной роли (лента/матрица/лента цели) и пересчитать общий статус.
fn set_wled_role_status(
    statuses: &Arc<Mutex<WledStatuses>>,
    runtime: &Arc<Mutex<Runtime>>,
    clients: &Arc<ClientRegistry>,
    role: WledRole,
    status: Option<&str>,
) {
    let combined = {
        let mut guard = statuses.lock().unwrap_or_else(|error| error.into_inner());
        let slot = match role {
            WledRole::Strip => &mut guard.strip,
            WledRole::Matrix => &mut guard.matrix,
            WledRole::Goal => &mut guard.goal,
        };
        *slot = status.map(str::to_string);
        combined_wled_status(&guard)
    };
    publish_wled_status(statuses, runtime, clients, combined);
}

/// Адрес устройства роли по текущим настройкам; выключенная интеграция или
/// пустой адрес дают `None`.
fn wled_role_base(config: &Arc<Mutex<ConfigFile>>, role: WledRole) -> Option<String> {
    let config = config.lock().unwrap_or_else(|error| error.into_inner());
    let parsed = WledConfig::from_json(config.get("wled").unwrap_or(&Value::Null));
    if !parsed.enabled {
        return None;
    }
    wled::base_url(match role {
        WledRole::Strip => &parsed.host,
        WledRole::Matrix => &parsed.matrix_host,
        WledRole::Goal => &parsed.goal_host,
    })
}

/// Колбэк статуса устройства для работника. Ответ от старого адреса после
/// смены настроек игнорируется.
fn wled_status_callback(
    config: &Arc<Mutex<ConfigFile>>,
    statuses: &Arc<Mutex<WledStatuses>>,
    runtime: &Arc<Mutex<Runtime>>,
    clients: &Arc<ClientRegistry>,
    role: WledRole,
) -> crate::integrations::wled::StatusFn {
    let config = Arc::clone(config);
    let statuses = Arc::clone(statuses);
    let runtime = Arc::clone(runtime);
    let clients = Arc::clone(clients);
    Arc::new(move |base: &str, status: &str| {
        if wled_role_base(&config, role).as_deref() != Some(base) {
            return;
        }
        set_wled_role_status(&statuses, &runtime, &clients, role, Some(status));
    })
}

/// Колбэк сведений об устройстве (`/json/info`) для работника.
fn wled_device_callback(
    config: &Arc<Mutex<ConfigFile>>,
    devices: &Arc<Mutex<Value>>,
    clients: &Arc<ClientRegistry>,
    role: WledRole,
) -> crate::integrations::wled::DeviceFn {
    let config = Arc::clone(config);
    let devices = Arc::clone(devices);
    let clients = Arc::clone(clients);
    Arc::new(move |base: &str, info: Value| {
        if wled_role_base(&config, role).as_deref() != Some(base) {
            return;
        }
        store_wled_device(&devices, &clients, role, info);
    })
}

/// Сохранить устройство роли и разослать полный кадр `wled_device`, чтобы
/// панель обновила строки «Лента/Матрица/Цель» сразу после проверки.
fn store_wled_device(
    devices: &Arc<Mutex<Value>>,
    clients: &Arc<ClientRegistry>,
    role: WledRole,
    info: Value,
) {
    let full = {
        let mut guard = devices.lock().unwrap_or_else(|error| error.into_inner());
        if let Value::Object(map) = &mut *guard {
            map.insert(
                match role {
                    WledRole::Strip => "strip",
                    WledRole::Matrix => "matrix",
                    WledRole::Goal => "goal",
                }
                .to_string(),
                info,
            );
        }
        guard.clone()
    };
    let frame = json!({ "type": event_types::WLED_DEVICE, "payload": full });
    clients.broadcast_text(&frame.to_string());
}

/// Заменить сведения об устройствах целиком (при смене настроек или выключении).
fn store_wled_devices(devices: &Arc<Mutex<Value>>, clients: &Arc<ClientRegistry>, info: Value) {
    *devices.lock().unwrap_or_else(|error| error.into_inner()) = info.clone();
    let frame = json!({ "type": event_types::WLED_DEVICE, "payload": info });
    clients.broadcast_text(&frame.to_string());
}

/// Дождаться итогов вспышек всех устройств: ошибка любого — ошибка команды.
async fn join_wled_results(
    receivers: Vec<oneshot::Receiver<Result<(), String>>>,
) -> Result<(), String> {
    let mut first_error: Option<String> = None;
    for rx in receivers {
        let result = match rx.await {
            Ok(result) => result,
            Err(_) => Err("worker stopped".to_string()),
        };
        if let Err(error) = result {
            if first_error.is_none() {
                first_error = Some(error);
            }
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Обновить статус службы в рантайме и разослать `connection_status` всем
/// клиентам — то же, что делал бы `bus_emit` для события шины.
fn emit_connection_status(
    runtime: &Arc<Mutex<Runtime>>,
    clients: &Arc<ClientRegistry>,
    service: &str,
    status: &str,
) {
    runtime
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .set_connection_status(service, status);
    let frame = json!({
        "type": event_types::CONNECTION_STATUS,
        "payload": { "service": service, "status": status },
    });
    clients.broadcast_text(&frame.to_string());
}

/// Отправить вспышку по всем настроенным устройствам: ленте — её эффект,
/// матрице — её. `false` — интеграция выключена или адресов нет.
fn send_wled_flash(
    config: &WledConfig,
    strip: &WledHandle,
    matrix: &WledHandle,
    style: &wled::FlashStyle,
) -> bool {
    if !config.enabled {
        return false;
    }
    let targets = config.targets();
    if targets.is_empty() {
        return false;
    }
    for target in targets {
        let handle = if target.matrix { matrix } else { strip };
        handle.flash(FlashRequest {
            base: target.base,
            color: style.color,
            brightness: style.brightness,
            effect: style.effect.unwrap_or(target.effect),
            speed: style.speed,
            intensity: style.intensity,
            duration_ms: style.duration_ms,
            reply: None,
        });
    }
    true
}

fn wled_style_for_kind(parsed: &WledConfig, color: [u8; 3]) -> wled::FlashStyle {
    wled::FlashStyle {
        color,
        brightness: parsed.brightness,
        speed: parsed.speed,
        intensity: parsed.intensity,
        duration_ms: parsed.duration_ms,
        effect: None,
    }
}

/// Вспышка WLED по виду события: цвет из таблицы, остальное — из настроек.
/// Выключенная интеграция и пустые адреса — молча ничего.
fn flash_wled_for_event(
    kind: &str,
    config: &Arc<Mutex<ConfigFile>>,
    strip: &WledHandle,
    matrix: &WledHandle,
) {
    let parsed = {
        let config = config.lock().unwrap_or_else(|error| error.into_inner());
        WledConfig::from_json(config.get("wled").unwrap_or(&Value::Null))
    };
    let style = wled_style_for_kind(&parsed, wled::color_for_kind(kind));
    send_wled_flash(&parsed, strip, matrix, &style);
}

/// Вспышка на алерт шины. Если награда заведена командой WLED, общий цвет
/// награды не шлём: свой эффект придёт следующим событием, и лишняя вспышка
/// перед ним была бы миганием. На матрице с включённым текстом события
/// вместо цветовой вспышки идёт бегущая строка.
fn flash_wled_for_alert(
    alert: &Value,
    config: &Arc<Mutex<ConfigFile>>,
    strip: &WledHandle,
    matrix: &WledHandle,
) {
    let Some(kind) = alert.get("kind").and_then(Value::as_str) else {
        return;
    };
    let parsed = {
        let config = config.lock().unwrap_or_else(|error| error.into_inner());
        WledConfig::from_json(config.get("wled").unwrap_or(&Value::Null))
    };
    if !parsed.enabled {
        return;
    }
    if kind == "reward" {
        let title = alert
            .get("rewardTitle")
            .and_then(Value::as_str)
            .unwrap_or("");
        if wled::match_command(&parsed.commands, "", title).is_some() {
            return;
        }
    }
    let color = wled::color_for_kind(kind);
    if parsed.matrix_event_text {
        if let (Some(matrix_base), Some(text)) = (
            wled::base_url(&parsed.matrix_host),
            wled::matrix_event_text(alert),
        ) {
            if let Some(strip_base) = wled::base_url(&parsed.host) {
                strip.flash(FlashRequest {
                    base: strip_base,
                    color,
                    brightness: parsed.brightness,
                    effect: parsed.effect,
                    speed: parsed.speed,
                    intensity: parsed.intensity,
                    duration_ms: parsed.duration_ms,
                    reply: None,
                });
            }
            matrix.matrix_event(wled::MatrixTextRequest {
                base: matrix_base,
                text,
                color,
                brightness: parsed.brightness,
                speed: parsed.speed,
                duration_ms: parsed.duration_ms,
            });
            return;
        }
    }
    let style = wled_style_for_kind(&parsed, color);
    send_wled_flash(&parsed, strip, matrix, &style);
}

/// Запрос экрана счётчика на матрицу по текущим настройкам; `None` — матрица
/// не настроена или число фолловеров пока неизвестно.
fn wled_matrix_followers_request(
    parsed: &WledConfig,
    count: Option<u64>,
) -> Option<wled::MatrixFollowersRequest> {
    if !parsed.enabled {
        return None;
    }
    let base = wled::base_url(&parsed.matrix_host)?;
    let idle_mode = parsed.matrix_idle_mode == "followers";
    if idle_mode && count.is_none() {
        return None;
    }
    Some(wled::MatrixFollowersRequest {
        base,
        count: count.unwrap_or(0),
        color: wled::color_from_hex(&parsed.matrix_idle_color)
            .unwrap_or(wled::DEFAULT_MATRIX_IDLE_COLOR_RGB),
        brightness: parsed.brightness,
        serpentine: parsed.matrix_serpentine,
        idle_mode,
    })
}

/// Обновить экран счётчика на матрице после изменения счётчиков стрима.
fn sync_wled_matrix_followers(
    config: &Arc<Mutex<ConfigFile>>,
    matrix: &WledHandle,
    runtime: &Arc<Mutex<Runtime>>,
) {
    let parsed = {
        let config = config.lock().unwrap_or_else(|error| error.into_inner());
        WledConfig::from_json(config.get("wled").unwrap_or(&Value::Null))
    };
    if parsed.matrix_idle_mode != "followers" {
        return;
    }
    let count = runtime
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .follower_count()
        .filter(|value| *value >= 0.0)
        .map(|value| value.round() as u64);
    if let Some(request) = wled_matrix_followers_request(&parsed, count) {
        matrix.update_matrix_followers(request);
    }
}

/// Обновить шкалу цели доната на отдельной ленте WLED: доля current/target
/// рисуется по DDP, а при отсутствии цели лента гаснет.
fn sync_wled_goal_progress(config: &Arc<Mutex<ConfigFile>>, goal_handle: &WledHandle) {
    let (parsed, ratio) = {
        let config = config.lock().unwrap_or_else(|error| error.into_inner());
        let parsed = WledConfig::from_json(config.get("wled").unwrap_or(&Value::Null));
        let goal = config.get("goal").cloned().unwrap_or(Value::Null);
        let current = goal.get("current").and_then(Value::as_f64).unwrap_or(0.0);
        let target = goal.get("target").and_then(Value::as_f64).unwrap_or(0.0);
        let ratio = if target > 0.0 {
            Some((current / target).clamp(0.0, 1.0) as f32)
        } else {
            None
        };
        (parsed, ratio)
    };
    if !parsed.enabled {
        return;
    }
    let Some(base) = wled::base_url(&parsed.goal_host) else {
        return;
    };
    goal_handle.update_goal_progress(wled::GoalProgressRequest {
        base,
        ratio,
        color: wled::color_from_hex(&parsed.goal_color).unwrap_or(wled::DEFAULT_GOAL_COLOR_RGB),
        brightness: parsed.brightness,
    });
}

/// Свой эффект по команде за баллы канала: цвет, яркость, эффект и длительность
/// берутся из сохранённой записи `wled.effects`.
fn flash_wled_effect_for_event(
    effect_id: &str,
    config: &Arc<Mutex<ConfigFile>>,
    strip: &WledHandle,
    matrix: &WledHandle,
) {
    let parsed = {
        let config = config.lock().unwrap_or_else(|error| error.into_inner());
        WledConfig::from_json(config.get("wled").unwrap_or(&Value::Null))
    };
    let Some(effect) = wled::find_effect(&parsed.effects, effect_id) else {
        return;
    };
    let style = wled::FlashStyle {
        color: effect.color,
        brightness: effect.brightness,
        speed: parsed.speed,
        intensity: parsed.intensity,
        duration_ms: effect.duration_ms,
        effect: Some(effect.effect),
    };
    send_wled_flash(&parsed, strip, matrix, &style);
}

fn apply_bus_event(event: &Value, ctx: &BusContext) {
    let BusContext {
        config,
        runtime,
        queue,
        clients,
        obs,
        database,
        wled,
        wled_matrix,
        wled_goal,
        chat_bot,
        remote_scene,
        notifier,
        rates,
        hype_train,
    } = ctx;
    let kind = event["type"].as_str().unwrap_or("");
    let payload = event.get("payload").cloned().unwrap_or(Value::Null);
    match kind {
        "alert" => {
            publish_alert_static(&payload, config, queue, clients);
            apply_alert_side_effects(
                &payload, config, runtime, database, clients, rates, wled_goal,
            );
            flash_wled_for_alert(&payload, config, wled, wled_matrix);
            // Донат и фолловер — повод поблагодарить в чате, если владелец
            // написал текст в настройках бота.
            match payload.get("kind").and_then(Value::as_str) {
                Some("donation") => chat_bot.thank_donation(&payload),
                Some("follow") => {
                    // `stat_delta` приходит следом за `alert`, поэтому счётчик
                    // здесь ещё старый: итог — текущее число плюс прирост.
                    let current = runtime
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .follower_count();
                    chat_bot.thank_follower(&payload, current.map(|count| count + 1.0), 1.0);
                }
                _ => {}
            }
            // Нативное уведомление — как `onStreamAlert` в `main.js`: когда панель
            // в фокусе, реальные события не дублируются (решает оболочка).
            // Реплика ИИ идёт в той же пачке, что и донат, — второе уведомление
            // о ней было бы шумом.
            if payload.get("kind").and_then(Value::as_str) != Some("ai") {
                if let Some(notify) = notifier.get() {
                    notify(&payload);
                }
            }
        }
        "stat_snapshot" => {
            let stats = runtime
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .set_stats(&payload);
            broadcast_clients(clients, event_types::STAT_UPDATE, stats);
            sync_wled_matrix_followers(config, wled_matrix, runtime);
        }
        "stat_delta" => {
            let stats = runtime
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .adjust_stats(&payload);
            broadcast_clients(clients, event_types::STAT_UPDATE, stats);
            sync_wled_matrix_followers(config, wled_matrix, runtime);
        }
        "soundboard_play" => broadcast_clients(clients, event_types::SOUNDBOARD_PLAY, payload),
        "wled_effect_request" => {
            let effect_id = payload
                .get("effectId")
                .and_then(Value::as_str)
                .unwrap_or("");
            flash_wled_effect_for_event(effect_id, config, wled, wled_matrix);
        }
        "camera_angle_request" => {
            // Награда/событие просит ракурс — OBS переключит источники и
            // сообщит обратно `camera_angle_changed`.
            let angle_id = payload
                .get("angleId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if !angle_id.is_empty() {
                let obs = Arc::clone(obs);
                std::mem::drop(tauri::async_runtime::spawn(async move {
                    let _ = obs.set_camera_angle(&angle_id).await;
                }));
            }
        }
        "camera_filter_request" => {
            let filter_id = payload
                .get("filterId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if !filter_id.is_empty() {
                let obs = Arc::clone(obs);
                std::mem::drop(tauri::async_runtime::spawn(async move {
                    // Без срока — переключение текущего состояния, как в JS.
                    let _ = obs.trigger_camera_filter(&filter_id, None).await;
                }));
            }
        }
        "reward_scene_request" => {
            // Как `handleRemoteAction("SCENE_SET", { scene })`: маппинг сцен,
            // заставка, активная сцена и кадр пульту. Сам `SCENE_SET` живёт в
            // оболочке пульта — она и ставит обработчик.
            let scene = payload.get("scene").cloned().unwrap_or(Value::Null);
            if js_truthy(Some(&scene)) {
                if let Some(handler) = remote_scene.get() {
                    handler(json!({ "scene": scene }));
                }
            }
        }
        "goal_external_update" => {
            // Своя цель из сервиса донатов применяется только к той же кампании:
            // чужая сумма сбора закрывала полоску цели в OSE (см.
            // `apply_external_goal`). В журнал пишем обе суммы — без локальной
            // цели непонятно, почему обновление отброшено.
            let (goal, local_target, sync_enabled) = {
                let mut config = config.lock().unwrap_or_else(|error| error.into_inner());
                let local_target = config
                    .get("goal")
                    .and_then(|goal| goal.get("target"))
                    .cloned()
                    .unwrap_or(Value::Null);
                // Флаг читаем до применения: после него в секции уже новое значение.
                let sync_enabled = crate::state::config::goal_sync_from_services(&config);
                (
                    crate::state::config::apply_external_goal(&mut config, &payload),
                    local_target,
                    sync_enabled,
                )
            };
            match goal {
                Some(goal) => {
                    Logger::new("goal", None).info(
                        "goal updated by service",
                        Some(&json!({
                            "current": goal.get("current").cloned().unwrap_or(Value::Null),
                            "target": goal.get("target").cloned().unwrap_or(Value::Null),
                        })),
                    );
                    broadcast_clients(clients, event_types::GOAL_UPDATE, goal);
                    sync_wled_goal_progress(config, wled_goal);
                }
                None => Logger::new("goal", None).info(
                    "goal update from service ignored",
                    Some(&json!({
                        "current": payload.get("current").cloned().unwrap_or(Value::Null),
                        "target": payload.get("target").cloned().unwrap_or(Value::Null),
                        "localTarget": local_target,
                        "currency": payload.get("currency").cloned().unwrap_or(Value::Null),
                        "syncEnabled": sync_enabled,
                    })),
                ),
            }
        }
        "hype_train" => {
            let active = payload
                .get("active")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let level = payload.get("level").and_then(Value::as_i64).unwrap_or(0);
            let previous = {
                let mut state = hype_train.lock().unwrap_or_else(|error| error.into_inner());
                let previous = state
                    .as_ref()
                    .and_then(|value| value.get("level"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                *state = if active { Some(payload.clone()) } else { None };
                previous
            };
            broadcast_clients(clients, event_types::HYPE_TRAIN_UPDATE, payload.clone());
            // Карточка — только на новый уровень: `progress` приходит на
            // каждый вклад, и алерт на каждые сто бит забил бы очередь.
            if active && level > previous {
                publish_alert_static(
                    &json!({
                        "kind": "hype_train",
                        "level": level,
                        "total": payload.get("total").cloned().unwrap_or(Value::Null),
                        "goal": payload.get("goal").cloned().unwrap_or(Value::Null),
                    }),
                    config,
                    queue,
                    clients,
                );
                flash_wled_for_event("hype_train", config, wled, wled_matrix);
            }
        }
        "donatex_ai_event" => {
            // Ответ ИИ-персонажа DonateX — отдельному виджету, а не алертам.
            broadcast_clients(clients, event_types::DONATEX_AI_EVENT, payload);
        }
        "obs_program_scene" => {
            // Сцену переключили прямо в OBS: ставим её активной и заново
            // запускаем отсчёт, как полноценный `SCENE_SET`. Своя смена сцены
            // (пульт, награда, заставка) уже записала роль — повторное событие
            // OBS не должно сбрасывать таймер.
            let role = payload
                .get("scene")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if role.is_empty() {
                return;
            }
            let started_at = {
                let mut runtime = runtime.lock().unwrap_or_else(|error| error.into_inner());
                if runtime.active_scene() == role {
                    return;
                }
                let now = chrono::Utc::now().timestamp_millis();
                runtime.set_active_scene(&json!(role), now);
                runtime.scene_started_at()
            };
            broadcast_clients(
                clients,
                event_types::REMOTE_ACTION,
                json!({
                    "action": "SCENE_SET",
                    "payload": { "scene": role, "startedAt": started_at },
                }),
            );
        }
        "camera_angle_changed" => {
            let active = payload
                .get("activeCameraAngle")
                .cloned()
                .unwrap_or(Value::Null);
            runtime
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .set_active_camera_angle(&active);
            broadcast_clients(
                clients,
                event_types::CAMERA_ANGLE_UPDATE,
                json!({ "activeCameraAngle": active }),
            );
        }
        "camera_filter_changed" => {
            let filter_id = payload.get("filterId").cloned().unwrap_or(Value::Null);
            let active = js_truthy(payload.get("active"));
            runtime
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .set_active_filter(&filter_id, active);
            broadcast_clients(
                clients,
                event_types::CAMERA_FILTER_UPDATE,
                json!({ "filterId": filter_id, "active": active }),
            );
        }
        "reward_redeem" => {
            // Награда без алерта: сразу в «последние события» и в историю,
            // отдельным кадром — тикеру, чтобы очередь алертов её не глотала.
            let now = chrono::Utc::now().timestamp_millis();
            let recent = {
                let mut runtime = runtime.lock().unwrap_or_else(|error| error.into_inner());
                runtime.push_recent_event(&payload, now);
                runtime.recent_events().first().cloned()
            };
            if let Some(recent) = recent {
                broadcast_clients(clients, event_types::RECENT_EVENT, recent);
            }
            database
                .append_stream_event(&crate::server::utils::to_stream_event(&payload, false, now));
            broadcast_clients(clients, event_types::REWARD_REDEEM, payload);
        }
        "reward_tts" => {
            let text = payload.get("text").and_then(Value::as_str).unwrap_or("");
            if !text.is_empty() {
                broadcast_clients(clients, event_types::REWARD_TTS, json!({ "text": text }));
            }
        }
        _ => {}
    }
}

/// Побочные эффекты алерта — порт хвоста `bus.on("alert")` в `index.js`:
/// «последние события», запись в историю, счёт текущего стрима, цель сбора и
/// лучший донат. Колесо исключено — оно не событие стрима (см. JS).
fn apply_alert_side_effects(
    alert: &Value,
    config: &Arc<Mutex<ConfigFile>>,
    runtime: &Arc<Mutex<Runtime>>,
    database: &Arc<Database>,
    clients: &Arc<ClientRegistry>,
    rates: &crate::integrations::exchange_rates::Shared,
    wled_goal: &WledHandle,
) {
    let kind = alert.get("kind").and_then(Value::as_str).unwrap_or("");
    // Колесо и реплика ИИ — только картинка для алертов: в «последние
    // события» и историю они не идут, иначе один донат записывался бы дважды.
    if kind == "wheel_start" || kind == "wheel_winner" || kind == "ai" {
        return;
    }
    let now = chrono::Utc::now().timestamp_millis();

    // `amount: alert.amount ?? alert.count` — именно `null` уводит к `count`,
    // а `0` остаётся суммой.
    let amount = alert
        .get("amount")
        .filter(|value| !value.is_null())
        .cloned()
        .or_else(|| alert.get("count").cloned())
        .unwrap_or(Value::Null);
    let recent = {
        let mut runtime = runtime.lock().unwrap_or_else(|error| error.into_inner());
        runtime.push_recent_event(
            &json!({
                "kind": alert.get("kind").cloned().unwrap_or(Value::Null),
                "user": alert.get("user").cloned().unwrap_or(Value::Null),
                "amount": amount,
                "message": alert.get("message").cloned().unwrap_or(Value::Null),
                // Награде нужны название и сырой ввод: по ним лента и «последние
                // события» отличают её от обычного алерта с шаблоном сообщения.
                "rewardTitle": alert.get("rewardTitle").cloned().unwrap_or(Value::Null),
                "userInput": alert.get("userInput").cloned().unwrap_or(Value::Null),
                // Длительность подписки нужна «последним событиям» и тикеру:
                // по ней видно, что человек с каналом уже год, а не пришёл сегодня.
                "months": alert.get("months").cloned().unwrap_or(Value::Null),
                "streakMonths": alert.get("streakMonths").cloned().unwrap_or(Value::Null),
                "resub": alert.get("resub").cloned().unwrap_or(Value::Null),
                // Рейд без числа зрителей в ленте выглядит просто ником.
                "viewers": alert.get("viewers").cloned().unwrap_or(Value::Null),
            }),
            now,
        );
        runtime.recent_events().first().cloned()
    };
    if let Some(recent) = recent {
        broadcast_clients(clients, event_types::RECENT_EVENT, recent);
    }

    let is_test = js_truthy(alert.get("isTest"));
    database.append_stream_event(&crate::server::utils::to_stream_event(alert, is_test, now));

    if kind != "donation" {
        return;
    }
    // В JS сумма обязана быть числом: строка попадает в историю, а в счёт — нет.
    if alert.get("amount").and_then(Value::as_f64).is_none() {
        return;
    }
    // Тестовый донат существует только для проверки картинки: цель, касса
    // стрима и лучший донат от него не меняются. Иначе после каждой проверки
    // приходится вспоминать, какая сумма была до неё, и править её руками.
    if is_test {
        return;
    }
    // Подтянутые с DonationAlerts донаты случились в прошлой сессии — их в
    // «за этот стрим» не считаем (цель и лучший донат при этом обновляем).
    let donation_currency =
        crate::state::currency_code(alert.get("currency").unwrap_or(&Value::Null));
    let donated = js_number_or_zero(alert.get("amount"));
    if !js_truthy(alert.get("recovered")) {
        let session = runtime
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .add_donation_to_session(
                alert.get("amount").unwrap_or(&Value::Null),
                alert.get("currency").unwrap_or(&Value::Null),
            );
        // Итог считается в базовой валюте из настроек; пересчёт на показе —
        // после смены валюты старый итог не останется в чужой единице.
        let base_currency = {
            let config = config.lock().unwrap_or_else(|error| error.into_inner());
            crate::state::currency_code(config.get("base_currency").unwrap_or(&Value::Null))
        };
        let session =
            crate::state::runtime::session_payload(&session, &base_currency, |amount, from, to| {
                crate::integrations::exchange_rates::convert(rates, amount, from, to)
            });
        broadcast_clients(clients, event_types::SESSION_STATS, session);
    }
    let (goal, top) = {
        let mut config = config.lock().unwrap_or_else(|error| error.into_inner());
        // Цель ведётся в одной валюте: $100 не должны прибавляться как 100 ₽.
        // Чужую сумму пересчитываем по курсу, если он загружен; без курса
        // цель не двигаем — «без изменений» честнее неверного числа.
        let goal_currency = config
            .get("goal")
            .and_then(|goal| goal.get("currency"))
            .map(crate::state::currency_code)
            .unwrap_or_else(|| crate::state::currency_code(&Value::Null));
        let converted = if donation_currency == goal_currency {
            Some(donated)
        } else {
            crate::integrations::exchange_rates::convert(
                rates,
                donated,
                &donation_currency,
                &goal_currency,
            )
        };
        let goal = converted.map(|value| {
            // Копейки в цели не нужны, а курс даёт длинную дробь.
            let value = (value * 100.0).round() / 100.0;
            crate::state::config::add_to_goal(&mut config, &json!(value))
        });
        let top = crate::state::scenes::maybe_update_top_donation(
            &mut config,
            &json!({
                "user": alert.get("user").cloned().unwrap_or(Value::Null),
                "amount": alert.get("amount").cloned().unwrap_or(Value::Null),
                "currency": alert.get("currency").cloned().unwrap_or(Value::Null),
            }),
        );
        (goal, top)
    };
    if let Some(goal) = &goal {
        Logger::new("goal", None).info(
            "goal updated by donation",
            Some(&json!({
                "amount": donated,
                "currency": donation_currency,
                "current": goal.get("current").cloned().unwrap_or(Value::Null),
                "target": goal.get("target").cloned().unwrap_or(Value::Null),
            })),
        );
    }
    if let Some(goal) = goal {
        broadcast_clients(clients, event_types::GOAL_UPDATE, goal);
        sync_wled_goal_progress(config, wled_goal);
    }
    if let Some(top) = top {
        broadcast_clients(clients, event_types::TOP_DONATION_UPDATE, top);
    }
}

/// Побочные эффекты сообщения чата — порт `bus.on("chat_message")` из
/// `index.js`: запись в историю (с id текущей сессии), розыгрыш и опрос по
/// команде из чата. Тестовые сообщения историю и команды не трогают.
fn apply_chat_side_effects(
    message: &Value,
    database: &Arc<Database>,
    session: &Arc<Mutex<Option<Value>>>,
    runtime: &Arc<Mutex<Runtime>>,
    config: &Arc<Mutex<ConfigFile>>,
    clients: &Arc<ClientRegistry>,
) {
    let is_test = js_truthy(message.get("isTest"));
    if !is_test {
        let session_id = session
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .as_ref()
            .and_then(|session| session.get("id"))
            .cloned();
        if let Some(session_id) = session_id {
            let mut row = match message {
                Value::Object(map) => map.clone(),
                _ => Map::new(),
            };
            row.insert("sessionId".to_string(), session_id);
            database.append_chat(&Value::Object(row));
        }
    }
    if is_test {
        return;
    }

    let user = message.get("user").cloned().unwrap_or(Value::Null);
    let text = message.get("message").cloned().unwrap_or(Value::Null);

    let giveaway = runtime
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .handle_giveaway_chat(&user, &text);
    if let Some(giveaway) = giveaway {
        broadcast_clients(
            clients,
            event_types::GIVEAWAY_UPDATE,
            json!({ "giveaway": giveaway }),
        );
        broadcast_clients(
            clients,
            event_types::GIVEAWAY_PARTICIPANTS,
            json!({
                "count": giveaway.get("count").cloned().unwrap_or(Value::Null),
                "participants": giveaway.get("participants").cloned().unwrap_or(Value::Null),
            }),
        );
    }

    let poll = {
        let mut runtime = runtime.lock().unwrap_or_else(|error| error.into_inner());
        let config = config.lock().unwrap_or_else(|error| error.into_inner());
        crate::state::poll::handle_poll_chat(&mut runtime, &config, &user, &text)
    };
    if let Some(poll) = poll {
        broadcast_clients(clients, event_types::POLL_UPDATE, json!({ "poll": poll }));
    }
}

/// Публиковать алерт из события шины: длительность — по словарю, тест и
/// пропущенный донат — в мету, выключенная очередь рассылает напрямую
/// (как `bus.on("alert")` в JS).
fn publish_alert_static(
    alert: &Value,
    config: &Arc<Mutex<ConfigFile>>,
    queue: &Arc<AlertQueue>,
    clients: &Arc<ClientRegistry>,
) {
    let mut with_duration = alert.clone();
    if let Value::Object(map) = &mut with_duration {
        let kind = map
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("follow")
            .to_string();
        let message = map
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let duration = crate::protocol::alert_duration_for(&kind, &message);
        map.entry("durationMs".to_string())
            .or_insert(Value::from(duration));
        // Слот-машина: исход доната считается один раз здесь, на сервере, и
        // уезжает в том же кадре алерта — все Browser Sources показывают одну
        // и ту же комбинацию.
        if kind == "donation" {
            map.insert("slotRoll".to_string(), crate::alerts::slot_roll());
        }
    }
    let enabled = {
        let config = config.lock().unwrap_or_else(|error| error.into_inner());
        crate::state::config::alert_queue_config(&config)["enabled"] != Value::Bool(false)
    };
    if !enabled {
        broadcast_clients(clients, event_types::ALERT, with_duration.clone());
        broadcast_donation_media(config, clients, &with_duration);
        return;
    }
    let is_test = js_truthy(with_duration.get("isTest"));
    queue.enqueue(
        &with_duration,
        &EnqueueMeta {
            force: is_test,
            ignore_pause: is_test,
            recovered: js_truthy(with_duration.get("recovered")),
            front: false,
        },
    );
}

/// Журнал доходит до панели тем же кадром, что `bus.on("terminal_log")` в JS.
struct ClientLogBus {
    clients: Arc<ClientRegistry>,
}

impl LogBus for ClientLogBus {
    fn emit(&self, event: &str, entry: &Value) {
        let text = json!({ "type": event, "payload": entry }).to_string();
        self.clients.broadcast_text(&text);
    }
}

/// Разослать кадр `{ type, payload }` всем клиентам.
fn broadcast_clients(clients: &ClientRegistry, kind: &str, payload: Value) {
    let text = json!({ "type": kind, "payload": payload }).to_string();
    clients.broadcast_text(&text);
}

/// Подобрать медиа для донат-алерта и разослать его оверлею.
///
/// Блокировка настроек отпускается до рассылки: `set_config` берёт тот же замок
/// из команды панели.
fn broadcast_donation_media(
    config: &Arc<Mutex<ConfigFile>>,
    clients: &Arc<ClientRegistry>,
    alert: &Value,
) {
    let payload = {
        let config = config.lock().unwrap_or_else(|error| error.into_inner());
        crate::state::donation_media::alert_payload(&config, alert)
    };
    if let Some(payload) = payload {
        broadcast_clients(clients, event_types::DONATION_MEDIA_PLAY, payload);
    }
}

/// Кадр `twitch_action_result`: `action` идёт первым, затем поля результата —
/// как `{ action, ...result }` в JS.
fn action_frame(action: &str, result: Value) -> Value {
    let mut payload = Map::new();
    payload.insert("action".to_string(), Value::from(action));
    if let Value::Object(fields) = result {
        for (key, value) in fields {
            payload.insert(key, value);
        }
    }
    json!({ "type": event_types::TWITCH_ACTION_RESULT, "payload": payload })
}

/// Кадр ответа на чтение/правку информации о стриме.
fn stream_info_frame(payload: Value) -> Value {
    json!({ "type": event_types::STREAM_INFO_RESULT, "payload": payload })
}

/// Ответ по выключенному сервису: ни запроса, ни ошибки — панель такие
/// результаты отбрасывает и молчит.
fn service_disabled() -> Value {
    json!({ "ok": false, "error": "disabled" })
}

/// Момент доната в миллисекундах — для порядка «от старых к новым».
fn donated_at(donation: &Value) -> f64 {
    donation
        .get("createdAt")
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
}

/// Отобрать донаты, которых ещё не было: не показанные сервисом и с `sourceId`,
/// которого нет в истории; от старых к новым (как в JS).
fn missed_donations(donations: &[Value], known: &HashSet<String>) -> Vec<Value> {
    let mut missed: Vec<Value> = donations
        .iter()
        .filter(|donation| !js_truthy(donation.get("shown")))
        .filter(|donation| {
            donation
                .get("sourceId")
                .and_then(Value::as_str)
                .map(|id| !id.is_empty() && !known.contains(id))
                .unwrap_or(true)
        })
        .cloned()
        .collect();
    missed.sort_by(|a, b| {
        donated_at(a)
            .partial_cmp(&donated_at(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    missed
}

/// Кадр `alert_queue_update` с результатом добора донатов — как `report` в JS.
fn queue_report(
    queue: &Arc<AlertQueue>,
    config: &Arc<Mutex<ConfigFile>>,
    recover: Value,
) -> String {
    let mut snapshot = queue.snapshot();
    let enabled = {
        let config = config.lock().unwrap_or_else(|error| error.into_inner());
        crate::state::config::alert_queue_config(&config)["enabled"] != Value::Bool(false)
    };
    if let Value::Object(map) = &mut snapshot {
        map.insert("enabled".to_string(), Value::Bool(enabled));
    }
    json!({
        "type": event_types::ALERT_QUEUE_UPDATE,
        "payload": { "queue": snapshot, "recover": recover },
    })
    .to_string()
}

/// Собрать payload `soundboard_play` по звуку из настроек; `None` — нет такого.
///
/// Заголовок — `title || rewardTitle || id`, имя пользователя — `user ||
/// "Stream Deck"`. Отсутствующие `audioFile`/`imageFile`/`videoFile` в JSON не
/// попадают: в JS они уходили как `undefined` и так же исчезали при
/// `JSON.stringify`.
fn soundboard_payload(config: &ConfigFile, sound_id: &str, user: &str) -> Option<Value> {
    let sound = config
        .get("soundboard")
        .and_then(|soundboard| soundboard.get("sounds"))
        .and_then(Value::as_array)
        .and_then(|sounds| {
            sounds
                .iter()
                .find(|sound| sound.get("id").and_then(Value::as_str) == Some(sound_id))
                .cloned()
        })?;
    let id = sound.get("id").cloned().unwrap_or(Value::Null);
    let title = sound
        .get("title")
        .filter(|value| js_truthy(Some(value)))
        .or_else(|| {
            sound
                .get("rewardTitle")
                .filter(|value| js_truthy(Some(value)))
        })
        .cloned()
        .unwrap_or_else(|| id.clone());
    let user = if user.is_empty() { "Stream Deck" } else { user };

    let mut payload = Map::new();
    payload.insert("soundId".to_string(), id);
    payload.insert("title".to_string(), title);
    payload.insert("user".to_string(), Value::from(user));
    for key in ["audioFile", "imageFile", "videoFile"] {
        if let Some(value) = sound.get(key) {
            payload.insert(key.to_string(), value.clone());
        }
    }
    Some(Value::Object(payload))
}

/// Собрать очередь алертов: правила из настроек, таймеры на рантайме, события —
/// в шину (аналоги `onPlay`/`onChange` в JS).
fn build_alert_queue(
    config: Arc<Mutex<ConfigFile>>,
    clients: Arc<ClientRegistry>,
) -> Arc<AlertQueue> {
    let rules = {
        let config = config.lock().unwrap_or_else(|error| error.into_inner());
        rules_from(&config)
    };

    let play_clients = Arc::clone(&clients);
    let play_config = Arc::clone(&config);
    let on_play: Arc<PlayFn> = Arc::new(move |item: &Value| {
        // Исход слот-машины добавляется в момент показа: очередь хранит только
        // свои поля и чужие (slotRoll) отбрасывает, а бросок нужен один на все
        // Browser Sources именно тогда, когда карточка выходит в эфир.
        let mut payload = item.clone();
        if let Value::Object(map) = &mut payload {
            if map.get("kind").and_then(Value::as_str) == Some("donation") {
                map.insert("slotRoll".to_string(), crate::alerts::slot_roll());
            }
        }
        let text = json!({ "type": event_types::ALERT, "payload": payload }).to_string();
        play_clients.broadcast_text(&text);
        // Медиа доната играет вместе с его алертом, а не в момент постановки
        // в очередь: иначе звук/видео обгоняли бы карточку на несколько секунд.
        broadcast_donation_media(&play_config, &play_clients, item);
    });

    let change_config = Arc::clone(&config);
    let change_clients = Arc::clone(&clients);
    let on_change: Arc<ChangeFn> = Arc::new(move |change: &Value| {
        let mut queue = change.clone();
        let reason = queue.get("reason").cloned().unwrap_or(Value::Null);
        if let Value::Object(map) = &mut queue {
            map.remove("reason");
            let enabled = {
                let config = change_config
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                crate::state::config::alert_queue_config(&config)["enabled"] != Value::Bool(false)
            };
            map.insert("enabled".to_string(), Value::Bool(enabled));
        }
        let text = json!({
            "type": event_types::ALERT_QUEUE_UPDATE,
            "payload": { "queue": queue, "reason": reason },
        })
        .to_string();
        change_clients.broadcast_text(&text);
    });

    AlertQueue::new(AlertQueueOptions {
        clock: None,
        schedule: Arc::new(schedule_timer),
        cancel: Arc::new(cancel_timer),
        on_play: Some(on_play),
        on_change: Some(on_change),
        rules: Some(rules),
        tail_ms: None,
    })
}

/// Правила очереди из настроек — с теми же умолчаниями, что у `normalize_config`
/// (поэтому очередь можно собирать до нормализации настроек).
fn rules_from(config: &ConfigFile) -> Rules {
    let queue = crate::state::config::alert_queue_config(config);
    Rules {
        min_amount: js_number_or_zero(queue.get("min_amount")).max(0.0),
        merge_same_user: queue.get("merge_same_user") != Some(&Value::Bool(false)),
        merge_window_sec: match queue.get("merge_window_sec").and_then(Value::as_f64) {
            // Как `set_rules`: только `max(0)`, без округления и обрезки до 600 —
            // JS берёт значение из конфига как есть.
            Some(seconds) => seconds.max(0.0),
            None => 20.0,
        },
    }
}

/// Серверный цикл «Колеса Фортуны» — порт `isSpinning` и трёх таймеров из
/// `createServer` (`server/index.js`).
///
/// В JS это жило в замыкании `createServer`; здесь — рядом с остальным живым
/// состоянием, потому что его правят и команды панели, и действия пульта.
/// Смысл тот же: спин считается идущим, пока страница колеса не пришлёт
/// `cmd_set_giveaway_winner`, а таймеры прячут колесо по окончании цикла и
/// крутят его снова в режиме выбывания.
pub struct WheelCycle {
    runtime: Arc<Mutex<Runtime>>,
    clients: Arc<ClientRegistry>,
    log_bus: Arc<dyn LogBus>,
    state: Mutex<WheelState>,
}

#[derive(Default)]
struct WheelState {
    spinning: bool,
    spin_timeout: Option<TimerId>,
    auto_spin: Option<TimerId>,
    hide: Option<TimerId>,
}

/// Предохранитель спина: страница колеса отвечает за ~5.3 с, берём с запасом.
const SPIN_TIMEOUT_MS: u64 = 15_000;
/// Пауза перед следующим спином в режиме выбывания (как `scheduleAutoSpin`).
const AUTO_SPIN_MS: u64 = 1_800;

impl WheelCycle {
    fn new(
        runtime: Arc<Mutex<Runtime>>,
        clients: Arc<ClientRegistry>,
        log_bus: Arc<dyn LogBus>,
    ) -> Arc<Self> {
        Arc::new(Self {
            runtime,
            clients,
            log_bus,
            state: Mutex::new(WheelState::default()),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, WheelState> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn is_spinning(&self) -> bool {
        self.lock().spinning
    }

    /// `clearWheelHide`: снять таймер автоскрытия (новый спин покажет колесо).
    pub fn clear_hide(&self) {
        if let Some(id) = self.lock().hide.take() {
            cancel_timer(id);
        }
    }

    /// `clearAutoSpin`: снять таймер следующего спина в режиме выбывания.
    pub fn clear_auto_spin(&self) {
        if let Some(id) = self.lock().auto_spin.take() {
            cancel_timer(id);
        }
    }

    /// `endSpin`: спин завершён, предохранитель снят.
    pub fn end_spin(&self) {
        let id = {
            let mut state = self.lock();
            state.spinning = false;
            state.spin_timeout.take()
        };
        if let Some(id) = id {
            cancel_timer(id);
        }
    }

    /// `clearAutoSpin` + `clearWheelHide` + `endSpin` — как в `WHEEL_START`,
    /// сбросе участников и остановке сервера.
    pub fn reset(&self) {
        self.clear_auto_spin();
        self.clear_hide();
        self.end_spin();
    }

    /// `beginSpin`: спин идёт, пока страница колеса не ответит победителем.
    ///
    /// Предохранитель — на случай, если страницу в OBS перезагрузили и ответа не
    /// будет никогда: иначе запрет на новый спин остался бы навсегда, и кнопка
    /// «Крутить» молча перестала бы работать до перезапуска приложения.
    pub fn begin_spin(self: &Arc<Self>) {
        let previous = {
            let mut state = self.lock();
            state.spinning = true;
            state.spin_timeout.take()
        };
        if let Some(id) = previous {
            cancel_timer(id);
        }
        let this = Arc::clone(self);
        let id = schedule_timer(
            Box::new(move || {
                let expired = {
                    let mut state = this.lock();
                    let expired = state.spinning;
                    state.spinning = false;
                    state.spin_timeout = None;
                    expired
                };
                if expired {
                    Logger::new("server", Some(Arc::clone(&this.log_bus))).warn(
                        "спин колеса не завершился: страница колеса не прислала победителя — запрет на новый спин снят",
                        None,
                    );
                }
            }),
            SPIN_TIMEOUT_MS,
        );
        self.lock().spin_timeout = Some(id);
    }

    /// `scheduleWheelHide`: спрятать колесо, когда карточка результата уйдёт.
    pub fn schedule_hide(self: &Arc<Self>, delay_ms: u64) {
        self.clear_hide();
        let this = Arc::clone(self);
        let id = schedule_timer(
            Box::new(move || {
                this.lock().hide = None;
                if this.lock().spinning {
                    return; // только что запустили новый спин — не скрываем
                }
                broadcast_clients(
                    &this.clients,
                    event_types::GIVEAWAY_WHEEL,
                    json!({ "sectors": [] }),
                );
            }),
            delay_ms,
        );
        self.lock().hide = Some(id);
    }

    /// `scheduleAutoSpin`: в режиме выбывания крутить следующего.
    pub fn schedule_auto_spin(self: &Arc<Self>) {
        self.clear_auto_spin();
        let this = Arc::clone(self);
        let id = schedule_timer(
            Box::new(move || {
                this.lock().auto_spin = None;
                this.spin_if_idle();
            }),
            AUTO_SPIN_MS,
        );
        self.lock().auto_spin = Some(id);
    }

    /// Общий путь спина (`CMD_SPIN_WHEEL`, `WHEEL_SPIN`, автоспин):
    /// `clearWheelHide`; если уже крутится — выйти; иначе разослать сектора,
    /// выбрать победителя и запустить спин. `true` — спин начался.
    pub fn spin_if_idle(self: &Arc<Self>) -> bool {
        self.clear_hide();
        if self.lock().spinning {
            return false;
        }
        let (sectors, winner) = {
            let mut runtime = self
                .runtime
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let sectors = runtime.giveaway_snapshot()["participants"].clone();
            (sectors, runtime.pick_random_winner())
        };
        broadcast_clients(
            &self.clients,
            event_types::GIVEAWAY_WHEEL,
            json!({ "sectors": sectors }),
        );
        let Some(winner) = winner else {
            return false;
        };
        self.begin_spin();
        broadcast_clients(
            &self.clients,
            event_types::GIVEAWAY_SPIN,
            json!({ "winner": winner }),
        );
        true
    }

    /// Конец раунда после `cmd_set_giveaway_winner`: `endSpin` и следующий шаг —
    /// автоспин при выбывании или автоскрытие, когда цикл закончен.
    pub fn finish_round(self: &Arc<Self>, giveaway: &Value) {
        self.end_spin();
        let is_final = js_truthy(giveaway.get("isFinalWinner"));
        let is_elimination = js_truthy(giveaway.get("eliminationMode")) && !is_final;
        if is_elimination {
            self.schedule_auto_spin();
        } else if crate::server::utils::should_hide_wheel_after_spin(giveaway) {
            let delay = crate::protocol::alert_duration_ms("wheel_winner").unwrap_or(8000) as u64;
            self.schedule_hide(delay);
        }
    }
}

/// Таймеры очереди: идентификатор → отмена.
fn timers() -> &'static Mutex<HashMap<TimerId, oneshot::Sender<()>>> {
    static TIMERS: OnceLock<Mutex<HashMap<TimerId, oneshot::Sender<()>>>> = OnceLock::new();
    TIMERS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Поставить таймер очереди: через `ms` вызвать `on_fire`, если не отменили.
fn schedule_timer(on_fire: Box<dyn FnOnce() + Send>, ms: u64) -> TimerId {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::SeqCst) + 1;
    let (sender, receiver) = oneshot::channel::<()>();
    timers()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(id, sender);
    std::mem::drop(tauri::async_runtime::spawn(async move {
        // Отмена приходит раньше срока — тогда таймер просто не срабатывает.
        let cancelled = tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(ms)) => false,
            _ = receiver => true,
        };
        forget_timer(id);
        if !cancelled {
            on_fire();
        }
    }));
    id
}

/// Снять таймер очереди.
fn cancel_timer(id: TimerId) {
    if let Some(sender) = timers()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .remove(&id)
    {
        let _ = sender.send(());
    }
}

/// Забыть отработавший таймер, чтобы карта не росла.
fn forget_timer(id: TimerId) {
    timers()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .remove(&id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::paths::Storage;
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn badge_endpoints_use_the_global_and_channel_paths() {
        let (global, channel) = badge_urls("12345");
        // Глобальные наборы — отдельный путь `/global`. Без него Twitch
        // отвечает 400 на канальный адрес без `broadcaster_id`, и картинки
        // значков не загружаются вовсе.
        assert_eq!(global, "https://api.twitch.tv/helix/chat/badges/global");
        assert_eq!(
            channel.as_deref(),
            Some("https://api.twitch.tv/helix/chat/badges?broadcaster_id=12345")
        );
        // Без канала спрашиваем только глобальные наборы.
        assert!(badge_urls("").1.is_none());
    }

    /// Временный каталог с шаблоном настроек: так `Diagnostics::open` проходит
    /// тот же путь, что и при первом запуске приложения.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let index = COUNTER.fetch_add(1, Ordering::SeqCst);
            let dir = std::env::temp_dir().join(format!(
                "ose-diagnostics-{}-{label}-{index}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("временный каталог должен создаваться");
            fs::write(dir.join("config.example.json"), "{\n  \"port\": 8710\n}\n")
                .expect("шаблон должен записываться");
            Self(dir)
        }

        fn storage(&self) -> Storage {
            Storage::beside_sources(self.0.clone())
        }

        fn write_config(&self, text: &str) {
            fs::write(self.0.join("config.json"), text).expect("настройки должны записываться");
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    #[test]
    fn port_comes_from_config_and_survives_bad_input() {
        for (text, expected) in [
            (Some("{\"port\":1234}"), Some(1234)),
            (Some("{\"port\":\"1234\"}"), None), // строка — не число
            (Some("{\"port\":70000}"), None),    // вне диапазона u16
            (Some("{\"port\":0}"), Some(0)),
            // Битый файл уходит в карантин, а настройки разворачиваются из
            // шаблона поставки — значит, и порт берётся оттуда.
            (Some("не json"), Some(8710)),
            (Some("{\"other\":1}"), None), // поля нет — решает вызывающий
            (None, Some(8710)),            // первого запуска тоже касается
        ] {
            let dir = TempDir::new("port");
            if let Some(text) = text {
                dir.write_config(text);
            }

            let diagnostics =
                Diagnostics::open(dir.storage()).expect("диагностика должна открыться");
            assert_eq!(diagnostics.configured_port(), expected, "вход: {text:?}");
        }
    }

    #[test]
    fn health_report_is_the_short_shape_the_panel_expects() {
        let dir = TempDir::new("health");
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");

        let report = diagnostics.health_report(8710, true);

        assert_eq!(report["ok"], json!(true));
        assert_eq!(report["port"], json!(8710));
        assert_eq!(report["listening"], json!(true));
        assert_eq!(report["server"]["clients"], json!(0));
        assert_eq!(report["version"], json!(env!("CARGO_PKG_VERSION")));
        // Пути в сетевой отчёт не попадают — это проверяет и сам health.
        let data_dir = dir.0.to_string_lossy().to_string();
        assert!(
            !report.to_string().contains(&data_dir),
            "путь к каталогу данных виден в отчёте: {report}"
        );
        assert_eq!(report["problems"], json!([]));
    }

    #[test]
    fn support_bundle_has_config_summary_files_and_no_paths() {
        let dir = TempDir::new("bundle");
        // Секрет лежит открытым текстом (как после ввода ключа в панели): при
        // открытии он расшифровывается не хуже, а в отчёт идёт только факт.
        dir.write_config(
            "{\"port\":8710,\"twitch\":{\"channel\":\"halantar\",\"clientSecret\":\"живой-секрет\"}}",
        );
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");

        let bundle = diagnostics.support_bundle(8710, true);
        let text = diagnostics.support_bundle_text(8710, true);

        assert_eq!(bundle["config"]["twitch"]["channel"], json!("halantar"));
        // Секрет из файла настроек в отчёт не попал.
        assert_eq!(
            bundle["config"]["filledFields"],
            json!(["twitch.clientSecret"])
        );
        assert!(!bundle.to_string().contains("живой-секрет"));
        assert!(bundle["config"]["twitch"]["clientSecret"].is_null());
        assert_eq!(bundle["integrity"]["backups"], json!([]));
        // Файлы данных перечислены по имени, без путей.
        let files: Vec<&str> = bundle["dataFiles"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|file| file["name"].as_str())
            .collect();
        assert!(files.contains(&"config.json"), "{files:?}");
        // Адрес пульта попадает в отчёт (как `remoteUrl` в JS) — с портом.
        let remote = bundle["environment"]["remoteUrl"]
            .as_str()
            .expect("адрес пульта должен быть в отчёте");
        assert!(remote.contains(":8710/remote"), "{remote}");
        assert!(text.starts_with('\u{FEFF}'));
        assert!(text.contains("== Настройки (без секретов) =="));
    }

    #[test]
    fn an_unreadable_saved_secret_is_flagged_for_the_panel() {
        let dir = TempDir::new("secret-unreadable");
        // Так выглядит конфиг, перенесённый с другой машины: зашифровать нечем.
        dir.write_config(r#"{ "donationAlerts": { "clientSecret": "enc:AAAA" } }"#);
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");

        let auth = &diagnostics.state_snapshot()["donationAlertsAuth"];
        // Секрет нечитаем: для сервиса он пуст, для пользователя — «введите заново».
        assert_eq!(auth["hasClientSecret"], json!(false));
        assert_eq!(auth["clientSecretUnreadable"], json!(true));
    }

    #[test]
    fn recovery_event_reaches_the_report() {
        let dir = TempDir::new("recovery");
        // Файл испорчен, копий нет — событие должно попасть в отчёт.
        dir.write_config("мусор без копий");
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");

        assert_eq!(diagnostics.recovery_events().len(), 1);
        let text = diagnostics.support_bundle_text(8710, true);
        assert!(text.contains("unrecoverable"), "{text}");
    }

    #[test]
    fn a_soundboard_trigger_builds_the_overlay_payload() {
        let dir = TempDir::new("soundboard");
        dir.write_config(
            r#"{ "soundboard": { "sounds": [
                { "id": "s1", "audioFile": "a.mp3", "imageFile": "a.png", "videoFile": "a.webm" },
                { "id": "s2", "rewardTitle": "Барабаны", "audioFile": "b.mp3" }
            ] } }"#,
        );
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");

        let config = diagnostics.config();
        // Ни `title`, ни `rewardTitle` — заголовком становится `id`.
        let first = soundboard_payload(&config, "s1", "Тест").expect("звук s1");
        assert_eq!(first["soundId"], json!("s1"));
        assert_eq!(first["title"], json!("s1"));
        assert_eq!(first["user"], json!("Тест"));
        assert_eq!(first["audioFile"], json!("a.mp3"));
        assert_eq!(first["imageFile"], json!("a.png"));
        // `videoFile` оверлей использует для видео в поп-апе звука.
        assert_eq!(first["videoFile"], json!("a.webm"));
        // Пустой `user` — «Stream Deck», `rewardTitle` — заголовок, а
        // отсутствующий `imageFile` в JSON не попадает.
        let second = soundboard_payload(&config, "s2", "").expect("звук s2");
        assert_eq!(second["title"], json!("Барабаны"));
        assert_eq!(second["user"], json!("Stream Deck"));
        assert!(second.get("imageFile").is_none());
        // Незнакомый звук — ничего.
        assert!(soundboard_payload(&config, "ghost", "Тест").is_none());
        drop(config);

        assert!(diagnostics.trigger_soundboard("s1", "Тест"));
        assert!(!diagnostics.trigger_soundboard("ghost", "Тест"));
    }

    #[test]
    fn a_foreign_currency_donation_reaches_the_goal_by_the_rate() {
        let dir = TempDir::new("currency-effects");
        dir.write_config(
            r#"{ "alertQueue": { "enabled": false },
                 "goal": { "title": "Цель", "target": 10000, "current": 500, "currency": "RUB" } }"#,
        );
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");
        let emit = diagnostics.integration_emit();

        emit(json!({
            "type": event_types::ALERT,
            "payload": { "kind": "donation", "user": "Вася", "amount": 100, "currency": "USD" },
        }));

        // Курсов ещё нет: цель не двигаем — $100 не превращаются в 100 ₽.
        assert_eq!(
            diagnostics.config().get("goal").unwrap()["current"],
            json!(500)
        );
        // А счёт стрима ведётся в базовой валюте: без курса чужой донат лежит
        // отдельно, но не теряется и не выдаётся за рубли.
        let session = diagnostics.session_stats();
        assert_eq!(session["count"], json!(1));
        assert_eq!(session["amount"], json!(0));
        assert_eq!(session["currency"], json!("RUB"));
        assert_eq!(
            session["amounts"],
            json!([{ "currency": "USD", "amount": 100 }])
        );
        assert_eq!(
            session["unconverted"],
            json!([{ "currency": "USD", "amount": 100 }])
        );

        // Загрузили курс: $100 — это 9250 ₽, цель растёт на эту сумму.
        let mut values = std::collections::HashMap::new();
        values.insert("USD".to_string(), 1.0);
        values.insert("RUB".to_string(), 92.5);
        crate::integrations::exchange_rates::store(&diagnostics.rates, values);

        emit(json!({
            "type": event_types::ALERT,
            "payload": { "kind": "donation", "user": "Петя", "amount": 100, "currency": "USD" },
        }));
        assert_eq!(
            diagnostics.config().get("goal").unwrap()["current"],
            json!(9750)
        );
        // Счёт стрима тоже считается в рублях по курсу — и оба доната, включая
        // тот, что пришёл до загрузки курсов, теперь в одном итоге.
        let session = diagnostics.session_stats();
        assert_eq!(session["amount"], json!(18500));
        assert_eq!(session["unconverted"], json!([]));
    }

    #[test]
    fn a_donation_alert_records_history_goal_and_recent_events() {
        use crate::storage::history::QueryOptions;

        let dir = TempDir::new("alert-effects");
        dir.write_config(
            r#"{ "alertQueue": { "enabled": false },
                 "goal": { "title": "Цель", "target": 1000, "current": 0, "currency": "RUB" } }"#,
        );
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");
        let emit = diagnostics.integration_emit();

        emit(json!({
            "type": event_types::ALERT,
            "payload": { "kind": "donation", "user": "Вася", "amount": 300, "currency": "RUB", "message": "Привет" },
        }));

        // Донат попал в историю — с именем и суммой.
        let page = diagnostics
            .database()
            .stream_events(&QueryOptions::default());
        assert_eq!(page.total, 1);
        assert_eq!(page.items[0]["username"], json!("Вася"));
        assert_eq!(page.items[0]["amount"], json!(300));

        // «Последние события» — свежий донат первым.
        let recent = diagnostics.runtime().recent_events().to_vec();
        assert_eq!(recent[0]["kind"], json!("donation"));
        assert_eq!(recent[0]["user"], json!("Вася"));

        // Цель сбора и счёт текущего стрима.
        assert_eq!(
            diagnostics.config().get("goal").unwrap()["current"],
            json!(300)
        );
        assert_eq!(diagnostics.runtime().session_donations()["count"], json!(1));
    }

    #[test]
    fn a_test_donation_stays_out_of_the_money_counters() {
        use crate::storage::history::QueryOptions;

        let dir = TempDir::new("test-donation-effects");
        dir.write_config(
            r#"{ "alertQueue": { "enabled": false },
                 "goal": { "title": "Цель", "target": 1000, "current": 250, "currency": "RUB" } }"#,
        );
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");
        let emit = diagnostics.integration_emit();

        emit(json!({
            "type": event_types::ALERT,
            "payload": {
                "kind": "donation", "user": "Тест", "amount": 500,
                "currency": "RUB", "message": "Проверка", "isTest": true,
            },
        }));

        // Тест виден в истории и «последних событиях» — его и проверяют.
        let page = diagnostics
            .database()
            .stream_events(&QueryOptions::default());
        assert_eq!(page.items[0]["is_test"], json!(true));
        assert_eq!(
            diagnostics.runtime().recent_events()[0]["user"],
            json!("Тест")
        );

        // Но цель, касса стрима и лучший донат остаются прежними.
        assert_eq!(
            diagnostics.config().get("goal").unwrap()["current"],
            json!(250)
        );
        assert_eq!(diagnostics.runtime().session_donations()["count"], json!(0));
        let top = diagnostics
            .config()
            .get("topDonation")
            .cloned()
            .unwrap_or(Value::Null);
        assert_ne!(top["amount"], json!(500));
    }

    #[test]
    fn a_resub_keeps_its_months_in_recent_events_and_history() {
        use crate::storage::history::QueryOptions;

        let dir = TempDir::new("resub-effects");
        dir.write_config(r#"{ "alertQueue": { "enabled": false } }"#);
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");
        let emit = diagnostics.integration_emit();

        emit(json!({
            "type": event_types::ALERT,
            "payload": {
                "kind": "sub", "user": "loyal", "tier": "2000",
                "months": 14, "resub": true,
            },
        }));

        // «Последние события» и история одинаково хранят стаж подписки:
        // без него продление не отличить от нового саба.
        let recent = diagnostics.runtime().recent_events().to_vec();
        assert_eq!(recent[0]["months"], json!(14));
        assert_eq!(recent[0]["resub"], json!(true));

        let page = diagnostics
            .database()
            .stream_events(&QueryOptions::default());
        assert_eq!(page.items[0]["months"], json!(14));
        assert_eq!(page.items[0]["resub"], json!(true));
    }

    #[test]
    fn the_camera_toggle_flips_the_persisted_flag() {
        let dir = TempDir::new("camera-toggle");
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");

        assert_eq!(
            diagnostics.database().camera_config()["enabled"],
            json!(true)
        );
        assert!(!diagnostics.toggle_camera_enabled());
        assert_eq!(
            diagnostics.database().camera_config()["enabled"],
            json!(false)
        );
        // Повторное нажатие возвращает камеру — флаг не блокируется навсегда.
        assert!(diagnostics.toggle_camera_enabled());
        assert_eq!(
            diagnostics.database().camera_config()["enabled"],
            json!(true)
        );
    }

    #[test]
    fn a_reward_without_an_alert_lands_in_history_and_recent_events() {
        use crate::storage::history::QueryOptions;

        let dir = TempDir::new("reward-effects");
        dir.write_config(r#"{ "alertQueue": { "enabled": false } }"#);
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");
        let emit = diagnostics.integration_emit();

        emit(json!({
            "type": "reward_redeem",
            "payload": {
                "kind": "reward",
                "user": "Вася",
                "rewardTitle": "Сменить сцену",
                "message": "brb",
                "userInput": "brb",
            },
        }));

        // Награда попадает в историю отдельным типом, а не как алерт.
        let page = diagnostics
            .database()
            .stream_events(&QueryOptions::default());
        assert_eq!(page.total, 1);
        assert_eq!(page.items[0]["type"], json!("reward"));
        assert_eq!(page.items[0]["username"], json!("Вася"));
        assert_eq!(page.items[0]["message"], json!("brb"));

        // И в «последние события» — с названием награды для ленты.
        let recent = diagnostics.runtime().recent_events().to_vec();
        assert_eq!(recent[0]["kind"], json!("reward"));
        assert_eq!(recent[0]["rewardTitle"], json!("Сменить сцену"));
    }

    #[test]
    fn only_unseen_donations_are_recovered_oldest_first() {
        let known: HashSet<String> = ["5".to_string()].into_iter().collect();
        let donations = vec![
            json!({ "sourceId": "9", "createdAt": 300, "shown": false, "user": "c" }),
            json!({ "sourceId": "5", "createdAt": 100, "shown": false, "user": "a" }),
            json!({ "sourceId": "7", "createdAt": 200, "shown": true, "user": "b" }),
            json!({ "sourceId": "8", "createdAt": 150, "shown": false, "user": "d" }),
            json!({ "createdAt": 50, "shown": false, "user": "e" }),
        ];
        let missed = missed_donations(&donations, &known);
        let users: Vec<&str> = missed
            .iter()
            .filter_map(|donation| donation["user"].as_str())
            .collect();
        // Известный по истории и показанный сервисом пропущены; без id — берём.
        assert_eq!(users, ["e", "d", "c"]);
    }

    #[test]
    fn a_stream_session_bounds_the_snapshot_and_records_chat() {
        let dir = TempDir::new("session");
        dir.write_config(r#"{ "twitch": { "channel": "halantar" } }"#);
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");
        diagnostics.start_stream_session();

        // Начало сессии попало в снимок — панель просит «только этот стрим».
        let started = diagnostics.state_snapshot()["sessionStartedAt"]
            .as_i64()
            .expect("время сессии");
        assert!(started > 0);

        // Сообщение чата записалось в историю с id сессии.
        let emit = diagnostics.chat_emit();
        emit(json!({
            "type": event_types::CHAT_MESSAGE,
            "payload": { "source": "twitch", "user": "viewer", "message": "привет" },
        }));
        let chat = diagnostics.database().chat(None);
        assert_eq!(chat.len(), 1);
        assert_eq!(chat[0]["username"], json!("viewer"));
        assert!(chat[0]["sessionId"].is_string());

        // Сессия закрывается и отмечается концом.
        diagnostics.end_stream_session();
        assert!(diagnostics.database().sessions()[0]["endedAt"].is_number());
    }

    #[test]
    fn a_service_logger_reaches_the_bus_and_marks_debug() {
        use axum::extract::ws::Message;
        use tokio::sync::mpsc;

        let dir = TempDir::new("logger");
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");
        let (tx, mut rx) = mpsc::unbounded_channel();
        diagnostics.clients().add("control".to_string(), false, tx);

        diagnostics.logger("server").info("привет", None);
        let frame = match rx.try_recv() {
            Ok(Message::Text(text)) => text.to_string(),
            other => panic!("ожидался текстовый кадр: {other:?}"),
        };
        let value: Value = serde_json::from_str(&frame).unwrap();
        assert_eq!(value["type"], json!("terminal_log"));
        assert_eq!(value["payload"]["service"], json!("server"));
        assert_eq!(value["payload"]["level"], json!("info"));
        assert_eq!(value["payload"]["message"], json!("привет"));
        assert_eq!(value["payload"]["data"], Value::Null);

        // Отладка идёт отдельным событием.
        diagnostics
            .logger("chat")
            .debug("кадр", Some(&json!({ "bytes": 371 })));
        let frame = match rx.try_recv() {
            Ok(Message::Text(text)) => text.to_string(),
            other => panic!("ожидался текстовый кадр: {other:?}"),
        };
        let value: Value = serde_json::from_str(&frame).unwrap();
        assert_eq!(value["type"], json!("debug_log"));
        assert_eq!(value["payload"]["data"]["bytes"], json!(371));
    }

    #[test]
    fn a_replayed_event_comes_back_and_a_missing_one_is_null() {
        let dir = TempDir::new("replay");
        dir.write_config(r#"{ "alertQueue": { "enabled": false } }"#);
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");
        diagnostics.database().append_stream_event(&json!({
            "id": "e1", "type": "donation", "username": "Вася", "amount": 300, "currency": "RUB",
        }));

        let record = diagnostics.replay_event(&json!("e1"));
        assert_eq!(record["username"], json!("Вася"));
        assert_eq!(record["type"], json!("donation"));
        assert_eq!(record["amount"], json!(300));

        // Неизвестный id — null, как в JS.
        assert_eq!(diagnostics.replay_event(&json!("нет")), Value::Null);
    }

    /// Пары «интерфейс, адрес» для проверки выбора адреса пульта.
    fn interfaces(list: &[(&str, &str)]) -> Vec<(String, Ipv4Addr)> {
        list.iter()
            .map(|(name, ip)| ((*name).to_string(), ip.parse().expect("адрес")))
            .collect()
    }

    #[test]
    fn the_remote_url_prefers_a_home_lan_address() {
        // `192.168.*` привычнее всего и берётся раньше `10.*` и `172.16–31.*`.
        let list = interfaces(&[
            ("Ethernet", "10.0.0.5"),
            ("Wi-Fi", "192.168.1.42"),
            ("Другая сеть", "172.20.0.9"),
        ]);
        assert_eq!(select_lan_ip(&list), Some("192.168.1.42".parse().unwrap()));
    }

    #[test]
    fn the_remote_url_skips_a_virtual_adapter_with_a_home_lan_address() {
        // VPN мог бы перехватить `192.168.*`, но телефону нужна настоящая сеть.
        let list = interfaces(&[
            ("WireGuard Tunnel", "192.168.9.1"),
            ("Ethernet", "10.1.2.3"),
        ]);
        assert_eq!(select_lan_ip(&list), Some("10.1.2.3".parse().unwrap()));
    }

    #[test]
    fn the_remote_url_ignores_addresses_outside_home_networks() {
        let list = interfaces(&[("Ethernet", "127.0.0.1"), ("Адаптер", "169.254.1.1")]);
        assert_eq!(select_lan_ip(&list), None);
    }

    #[test]
    fn the_remote_url_does_not_depend_on_interface_order() {
        // Иначе адрес пульта менялся бы от запуска к запуску.
        let forward = interfaces(&[("Ethernet", "192.168.0.9"), ("Wi-Fi", "192.168.0.5")]);
        let backward = interfaces(&[("Wi-Fi", "192.168.0.5"), ("Ethernet", "192.168.0.9")]);
        assert_eq!(select_lan_ip(&forward), select_lan_ip(&backward));
        assert_eq!(
            select_lan_ip(&forward),
            Some("192.168.0.5".parse().unwrap())
        );
    }

    #[test]
    fn a_rotated_access_code_changes_and_shows_up_in_the_remote_url() {
        let dir = TempDir::new("rotate");
        // Чужой код из правленого руками конфига считается отсутствующим.
        dir.write_config(r#"{ "remote_token": "чужой" }"#);
        let mut diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");
        diagnostics.normalize();

        let before = diagnostics.remote_token();
        assert_eq!(before.len(), 32);
        assert!(before.chars().all(|ch| ch.is_ascii_hexdigit()));

        let result = diagnostics.rotate_access_code();
        assert_eq!(result["ok"], json!(true));
        let after = diagnostics.remote_token();
        assert_ne!(after, before);
        let url = result["remoteUrl"].as_str().expect("адрес пульта");
        assert!(url.starts_with("http://"), "{url}");
        assert!(url.contains(&after), "{url}");
    }

    /// Оболочка-заглушка: считает вызовы и умеет отклонять хоткей.
    #[derive(Default)]
    struct FakeHud {
        reject_hotkey: AtomicBool,
        toggles: AtomicU64,
        chat_toggles: AtomicU64,
        displays: AtomicU64,
        port_reloads: AtomicU64,
    }

    impl HudHost for FakeHud {
        fn toggle_hud_edit(&self) -> bool {
            self.toggles.fetch_add(1, Ordering::SeqCst);
            true
        }

        fn hud_display_changed(&self) {
            self.displays.fetch_add(1, Ordering::SeqCst);
        }

        fn toggle_chat_hud(&self) {
            self.chat_toggles.fetch_add(1, Ordering::SeqCst);
        }

        fn chat_hud_display_changed(&self) {
            self.displays.fetch_add(1, Ordering::SeqCst);
        }

        fn chat_hud_config_changed(&self) {}

        fn register_hud_hotkey(&self, _hotkey: &str) -> bool {
            !self.reject_hotkey.load(Ordering::SeqCst)
        }

        fn register_chat_hud_hotkey(&self, _hotkey: &str) -> bool {
            !self.reject_hotkey.load(Ordering::SeqCst)
        }

        fn server_port_changed(&self, _previous: u16, _next: u16) {
            self.port_reloads.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn the_hud_edit_flag_is_stored_and_reaches_the_snapshot() {
        use axum::extract::ws::Message;
        use tokio::sync::mpsc;

        let dir = TempDir::new("hud-flag");
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");
        assert_eq!(diagnostics.state_snapshot()["hudEditMode"], json!(false));

        let (tx, mut rx) = mpsc::unbounded_channel();
        diagnostics.clients().add("overlay".to_string(), false, tx);

        diagnostics.set_hud_edit_mode(true);
        assert!(diagnostics.hud_edit_mode());
        assert_eq!(diagnostics.state_snapshot()["hudEditMode"], json!(true));

        // Свежий оверлей узнаёт режим из кадра — как `HUD_EDIT_MODE` в JS.
        let frame = match rx.try_recv() {
            Ok(Message::Text(text)) => text.to_string(),
            other => panic!("ожидался текстовый кадр: {other:?}"),
        };
        let value: Value = serde_json::from_str(&frame).unwrap();
        assert_eq!(value["type"], json!(event_types::HUD_EDIT_MODE));
        assert_eq!(value["payload"]["enabled"], json!(true));
    }

    #[test]
    fn the_hud_host_receives_toggles_and_can_reject_a_hotkey() {
        let dir = TempDir::new("hud-host");
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");
        let host = Arc::new(FakeHud::default());
        diagnostics.install_hud(host.clone());

        diagnostics.toggle_hud_edit_mode();
        assert!(diagnostics.hud_edit_mode());
        assert_eq!(host.toggles.load(Ordering::SeqCst), 1);

        diagnostics.toggle_chat_hud();
        assert_eq!(host.chat_toggles.load(Ordering::SeqCst), 1);
        diagnostics.hud_display_changed();
        diagnostics.chat_hud_display_changed();
        assert_eq!(host.displays.load(Ordering::SeqCst), 2);

        // Отказ регистрации хоткея доходит до вызывающего — команда оставит
        // прежнее значение и ответит `ok:false`, как в JS.
        assert!(diagnostics.register_hud_hotkey("Control+Shift+H"));
        host.reject_hotkey.store(true, Ordering::SeqCst);
        assert!(!diagnostics.register_chat_hud_hotkey("Control+Shift+L"));
    }

    #[test]
    fn the_port_reaches_the_shell_and_changes_with_the_listener() {
        let dir = TempDir::new("port-shell");
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");

        // Пока порт не привязан, отдаётся порт из настроек.
        assert_eq!(diagnostics.port(), 8710);

        let host = Arc::new(FakeHud::default());
        diagnostics.install_hud(host.clone());
        diagnostics.server_port_changed(8710, 9000);
        assert_eq!(host.port_reloads.load(Ordering::SeqCst), 1);

        // Привязка к настоящему порту — единый источник и для роутов, и для окон.
        diagnostics.set_port(9000);
        assert_eq!(diagnostics.port(), 9000);
    }

    #[test]
    fn without_a_shell_hotkeys_are_accepted_but_the_window_is_not_toggled() {
        let dir = TempDir::new("hud-none");
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");

        // Нет оболочки — регистрация считается успешной (как отсутствие
        // `onSetHudHotkey` в JS), а окно переключать некому.
        assert!(diagnostics.register_hud_hotkey("Control+Shift+H"));
        diagnostics.toggle_hud_edit_mode();
        assert!(!diagnostics.hud_edit_mode());
    }

    #[test]
    fn config_backup_slots_are_listed_and_restored() {
        use std::fs;

        let dir = TempDir::new("backups");
        dir.write_config(r#"{ "port": 8710, "twitch": { "channel": "old" } }"#);
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");

        // Слот 0 — в том же формате, в каком его пишет атомарный стор.
        let backup = crate::storage::atomic::backup_path(&dir.storage().config_path(), 0);
        fs::write(
            &backup,
            r#"{ "port": 8710, "twitch": { "channel": "restored", "enabled": false } }"#,
        )
        .expect("копия должна записываться");

        let list = diagnostics.list_config_backups();
        assert!(list
            .iter()
            .any(|slot| slot["slot"] == json!(0) && slot["valid"] == json!(true)));

        let result = diagnostics.restore_backup("config", 0);
        assert_eq!(result["ok"], json!(true));
        let channel = {
            let config = diagnostics.config();
            config
                .get("twitch")
                .and_then(|twitch| twitch.get("channel"))
                .cloned()
        };
        assert_eq!(channel, Some(json!("restored")));
    }

    #[test]
    fn restoring_a_config_backup_opens_sealed_secrets_before_saving() {
        use crate::storage::secrets::{labels, SecretStore};
        if !crate::storage::secrets::available() {
            return; // без системного хранилища шифровать нечем
        }

        let dir = TempDir::new("restore-secret");
        dir.write_config(r#"{ "port": 8710, "twitch": { "channel": "old" } }"#);
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");

        // В копии секрет лежит зашифрованным — как его пишет сам стор.
        let sealed = SecretStore::new().seal("ключ-из-копии", labels::TWITCH_CLIENT_SECRET);
        let backup = crate::storage::atomic::backup_path(&dir.storage().config_path(), 0);
        std::fs::write(
            &backup,
            format!(r#"{{ "port": 8710, "twitch": {{ "clientSecret": "{sealed}" }} }}"#),
        )
        .expect("копия должна записываться");

        let result = diagnostics.restore_backup("config", 0);
        assert_eq!(result["ok"], json!(true));

        // Секрет открыт при откате, а не сохранён зашифрованным второй раз.
        let config = diagnostics.config();
        assert_eq!(
            config.get("twitch").unwrap()["clientSecret"],
            json!("ключ-из-копии")
        );
    }

    #[test]
    fn a_missing_backup_or_unknown_target_is_reported() {
        let dir = TempDir::new("backups-missing");
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");

        // Слотов нет — откат не удался, но и не упал.
        for target in ["config", "database"] {
            let result = diagnostics.restore_backup(target, 2);
            assert_eq!(result["ok"], json!(false), "{target}");
            assert!(result["error"].is_string(), "{target}");
        }

        let unknown = diagnostics.restore_backup("nope", 0);
        assert_eq!(unknown["ok"], json!(false));
        assert!(unknown["error"].is_string());
    }

    #[test]
    fn longshot_polling_follows_a_visible_timer_widget() {
        let dir = TempDir::new("longshot");
        let diagnostics = Diagnostics::open(dir.storage()).expect("диагностика");

        // Пустая раскладка — опроса нет.
        assert!(!diagnostics.has_timer_widget());
        assert!(!diagnostics.longshot.is_active());

        // Видимый таймер (2D `timer` и 3D `grimhex-timer` — одна роль).
        for kind in ["timer", "grimhex-timer"] {
            diagnostics
                .database()
                .save_widgets(vec![json!({ "id": "t1", "type": kind })]);
            assert!(diagnostics.has_timer_widget(), "{kind}");
        }

        // Скрытый таймер опрос не держит.
        diagnostics.database().save_widgets(vec![
            json!({ "id": "t1", "type": "timer", "visible": false }),
        ]);
        assert!(!diagnostics.has_timer_widget());

        // Другой виджет — не таймер.
        diagnostics
            .database()
            .save_widgets(vec![json!({ "id": "c1", "type": "chat" })]);
        assert!(!diagnostics.has_timer_widget());

        // Синхронизация на неактивной раскладке в сеть не ходит.
        diagnostics.sync_longshot_activity();
        assert!(!diagnostics.longshot.is_active());
    }
}
