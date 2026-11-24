//! Встроенный MTProto-прокси Telegram.
//!
//! Раньше рядом с BLOKIROVKA жил отдельный `TgWsProxy.exe` (PyInstaller),
//! пусть и на скрытом рабочем столе. Теперь сетевой протокол из
//! TgWsProxy+ (MIT, см. `vendor/tg-ws-proxy-plus/NOTICE.md`) работает
//! прямо в нашем tokio-потоке: в диспетчере задач виден только один процесс.

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;

use crate::core::config::TgConfig;

/// Запущенный прокси. Останавливается отправкой сигнала в `oneshot`.
pub struct Handle {
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
    error: Arc<Mutex<Option<String>>>,
}

impl Handle {
    /// Задача завершилась сама (ошибка старта, занятый порт, паника).
    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().clone()
    }

    pub async fn stop(mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        let _ = tokio::time::timeout(Duration::from_secs(4), self.task).await;
    }
}

/// Собрать конфиг ядра из настроек приложения.
pub fn build_config(cfg: &TgConfig) -> Result<tg_ws_proxy_plus::config::Config, String> {
    let mut config = tg_ws_proxy_plus::config::Config::default();
    config.host = match cfg.host.trim() {
        "" | "localhost" => "127.0.0.1".to_string(),
        other => other.to_string(),
    };
    config.port = cfg.port;
    config.secret = cfg.secret.trim().to_ascii_lowercase();
    config.buf_kb = cfg.buffer_kb as usize;
    config.pool_size = cfg.pool_size as usize;
    config.cfproxy = cfg.use_cfproxy;
    config.h2 = cfg.use_h2;
    config.no_secure = cfg.no_secure;
    config.force_test_dc = cfg.force_test_dc;
    config.max_connections = 512;
    // Свой Cloudflare Worker заменяет публичный пул — так же, как в TgWsProxy.
    if let Some(domain) = cfg
        .worker_domain
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        config.cfproxy_worker_enabled = true;
        config.cfproxy_worker_domain = vec![domain.to_ascii_lowercase()];
    }
    config.validate().map_err(|err| format!("{err:#}"))?;
    Ok(config)
}

/// Запустить прокси в текущем tokio-рантайме. Порт занимается почти сразу,
/// но готовность всё равно проверяется опросом снаружи.
pub fn start(cfg: &TgConfig) -> Result<Handle, String> {
    let config = build_config(cfg)?;
    let (shutdown, wait) = tokio::sync::oneshot::channel();
    let error = Arc::new(Mutex::new(None));
    let slot = error.clone();
    let task = tokio::spawn(async move {
        let result = tg_ws_proxy_plus::server::run(config, async move {
            let _ = wait.await;
        })
        .await;
        if let Err(err) = result {
            let text = format!("{err:#}");
            tracing::error!("встроенный TgWsProxy: {text}");
            *slot.lock() = Some(text);
        }
    });
    Ok(Handle {
        shutdown: Some(shutdown),
        task,
        error,
    })
}
