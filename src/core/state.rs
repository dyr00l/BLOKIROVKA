//! Обученное состояние: лучшие стратегии по сетям, домены для VPN.
//! Хранится отдельно от пользовательского конфига, чтобы обновления не теряли знания.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::core::config::Paths;
use crate::util::atomic_write;

pub const STATE_VERSION: u32 = 1;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkState {
    /// Лучшая стратегия Zapret для этой сети (id стратегии).
    pub best_strategy: Option<String>,
    /// Несколько рабочих стратегий Zapret для быстрого переключения без перебора.
    pub working_strategies: Vec<String>,
    /// Когда подбирали стратегию (RFC3339).
    pub benchmarked_at: Option<String>,
    /// Unix-время последнего завершённого полного подбора.
    pub benchmarked_unix: Option<u64>,
    /// Лучший VPN-сервер для этой сети (id сервера).
    pub best_vpn_server: Option<String>,
    /// Рабочие VPN-серверы для этой сети (по убыванию качества).
    pub working_vpn_servers: Vec<String>,
    /// Краткие результаты проверки VPN-серверов (`id -> описание`).
    pub vpn_server_notes: BTreeMap<String, String>,
    /// Unix-время последнего подбора VPN-сервера.
    pub vpn_benchmarked_unix: Option<u64>,
    /// Домены, которые пришлось отправить в VPN.
    pub vpn_domains: Vec<String>,
    /// Приносил ли Zapret пользу в этой сети.
    pub dpi_useful: bool,
    pub last_seen: String,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LearnedState {
    pub version: u32,
    pub updated_at: String,
    pub networks: BTreeMap<String, NetworkState>,
    /// Отпечатки установленных приложений (`size:mtime_secs`), чтобы автоматически
    /// замечать обновления Discord/Telegram/браузеров и обновлять правила.
    pub app_versions: BTreeMap<String, String>,
}

impl Default for LearnedState {
    fn default() -> Self {
        Self {
            version: STATE_VERSION,
            updated_at: String::new(),
            networks: BTreeMap::new(),
            app_versions: BTreeMap::new(),
        }
    }
}

impl LearnedState {
    pub fn path(paths: &Paths) -> std::path::PathBuf {
        paths.state.join("learned.json")
    }

    pub fn load(paths: &Paths) -> Self {
        let path = Self::path(paths);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        match serde_json::from_str::<Self>(&text) {
            Ok(mut state) => {
                if state.version < STATE_VERSION {
                    state.version = STATE_VERSION;
                }
                state
            }
            Err(err) => {
                tracing::warn!("состояние обучения повреждено ({err}), начинаю заново");
                Self::default()
            }
        }
    }

    pub fn save(&mut self, paths: &Paths) {
        self.updated_at = crate::util::now_rfc3339();
        match serde_json::to_string_pretty(self) {
            Ok(text) => {
                if let Err(err) = atomic_write(&Self::path(paths), text.as_bytes()) {
                    tracing::warn!("не удалось сохранить обучение: {err}");
                }
            }
            Err(err) => tracing::warn!("не удалось сериализовать обучение: {err}"),
        }
    }

    pub fn network(&self, id: &str) -> Option<&NetworkState> {
        self.networks.get(id)
    }

    pub fn network_mut(&mut self, id: &str) -> &mut NetworkState {
        self.networks
            .entry(id.to_string())
            .or_insert_with(|| NetworkState {
                last_seen: crate::util::now_rfc3339(),
                ..Default::default()
            })
    }

    /// Убирает устаревшие сети, чтобы файл не рос бесконечно.
    pub fn prune(&mut self, keep: usize) {
        if self.networks.len() <= keep {
            return;
        }
        let mut keys: Vec<(String, String)> = self
            .networks
            .iter()
            .map(|(k, v)| (k.clone(), v.last_seen.clone()))
            .collect();
        keys.sort_by(|a, b| b.1.cmp(&a.1));
        for (key, _) in keys.into_iter().skip(keep) {
            self.networks.remove(&key);
        }
    }

    pub fn add_vpn_domains(&mut self, network: &str, domains: &[String]) {
        let entry = self.network_mut(network);
        for d in domains {
            let d = d.trim().trim_start_matches("*.").to_ascii_lowercase();
            if !d.is_empty() && !entry.vpn_domains.contains(&d) {
                entry.vpn_domains.push(d);
            }
        }
        entry.vpn_domains.sort();
        entry.vpn_domains.dedup();
    }
}

/// Проверка, что файл читается (используется в тестах и диагностике).
pub fn is_readable(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_domains_without_duplicates() {
        let mut s = LearnedState::default();
        s.add_vpn_domains("net", &["YouTube.com".into(), "*.youtube.com".into()]);
        s.add_vpn_domains("net", &["youtube.com".into(), "chatgpt.com".into()]);
        let n = s.network("net").unwrap();
        assert_eq!(n.vpn_domains, vec!["chatgpt.com", "youtube.com"]);
    }

    #[test]
    fn prune_keeps_newest() {
        let mut s = LearnedState::default();
        for i in 0..10 {
            let n = s.network_mut(&format!("net{i}"));
            n.last_seen = format!("2026-01-{:02}T00:00:00Z", i + 1);
        }
        s.prune(3);
        assert_eq!(s.networks.len(), 3);
        assert!(s.network("net9").is_some());
    }

    #[test]
    fn state_roundtrip() {
        let mut s = LearnedState::default();
        s.network_mut("net").best_strategy = Some("general-alt11".into());
        let text = serde_json::to_string(&s).unwrap();
        let back: LearnedState = serde_json::from_str(&text).unwrap();
        assert_eq!(
            back.network("net").unwrap().best_strategy.as_deref(),
            Some("general-alt11")
        );
    }
}
