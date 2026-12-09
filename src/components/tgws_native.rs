//! Встроенный MTProto-прокси Telegram.
//!
//! Раньше рядом с BLOKIROVKA жил отдельный `TgWsProxy.exe` (PyInstaller),
//! пусть и на скрытом рабочем столе. Теперь сетевой протокол из
//! TgWsProxy+ (MIT, см. `vendor/tg-ws-proxy-plus/NOTICE.md`) работает
//! прямо в нашем tokio-потоке: в диспетчере задач виден только один процесс.

use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use parking_lot::Mutex;
pub use tg_ws_proxy_plus::stats::StatsSnapshot;

use crate::core::config::TgConfig;

/// Запущенный прокси. Останавливается отправкой сигнала в `oneshot`.
pub struct Handle {
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
    error: Arc<Mutex<Option<String>>>,
    stats: Arc<tg_ws_proxy_plus::stats::Stats>,
    upstream_socks: Arc<RwLock<Option<SocketAddr>>>,
    media_refresh: tokio::sync::watch::Sender<u64>,
}

impl Handle {
    /// Задача завершилась сама (ошибка старта, занятый порт, паника).
    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().clone()
    }

    pub fn stats(&self) -> StatsSnapshot {
        self.stats.snapshot()
    }

    /// Переключает исходящие соединения TgWsProxy на локальный SOCKS5-порт VPN
    /// (или обратно в прямой режим при `None`) без перезапуска и обрыва чатов.
    pub fn set_upstream_socks(&self, addr: Option<SocketAddr>) {
        if let Ok(mut guard) = self.upstream_socks.write() {
            *guard = addr;
        }
    }

    pub fn has_upstream_socks(&self) -> bool {
        self.upstream_socks.read().ok().and_then(|g| *g).is_some()
    }

    /// Мягко обновляет только медиа-соединения (фото/видео/файлы) и пул H2/WS,
    /// не разрывая активные чаты и обмен сообщениями.
    pub fn refresh_media(&self) {
        let _ = self.media_refresh.send_modify(|v| *v = v.wrapping_add(1));
    }

    pub async fn stop(mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if tokio::time::timeout(Duration::from_secs(4), &mut self.task)
            .await
            .is_err()
        {
            self.task.abort();
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        self.task.abort();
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
    config.buf_kb = (cfg.buffer_kb as usize).clamp(64, 512);
    config.pool_size = (cfg.pool_size as usize).clamp(2, 8);
    config.cfproxy = cfg.use_cfproxy;
    config.h2 = cfg.use_h2;
    config.h2_max_connections = 3;
    config.h2_stream_window_kb = 1024;
    config.h2_connection_window_kb = 4096;
    config.no_secure = cfg.no_secure;
    config.force_test_dc = cfg.force_test_dc;
    config.max_connections = 512;
    // Свой Cloudflare Worker заменяет публичный пул - так же, как в TgWsProxy.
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
    let stats = Arc::new(tg_ws_proxy_plus::stats::Stats::default());
    let upstream_socks = Arc::new(RwLock::new(None));
    let (media_tx, media_rx) = tokio::sync::watch::channel(0u64);
    let slot = error.clone();
    let stats_run = stats.clone();
    let socks_run = upstream_socks.clone();
    let task = tokio::spawn(async move {
        let result = tg_ws_proxy_plus::server::run_with_control_and_refresh(
            config,
            stats_run,
            socks_run,
            media_rx,
            async move {
                let _ = wait.await;
            },
        )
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
        stats,
        upstream_socks,
        media_refresh: media_tx,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_validates() {
        let mut cfg = TgConfig::default();
        cfg.secret = "0123456789abcdef0123456789abcdef".to_string();
        build_config(&cfg).expect("конфиг TgWsProxy по умолчанию должен проходить validate()");
    }
}
