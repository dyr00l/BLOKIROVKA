//! Здоровье сервисов: окно последних проверок, гистерезис, агрегаты.

use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::core::probe::ProbeResult;
use crate::core::targets;

const WINDOW: usize = 5;
const FAIL_STREAK: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthLevel {
    Ok,
    Degraded,
    Down,
    Unknown,
}

impl HealthLevel {
    pub fn label(self) -> &'static str {
        match self {
            HealthLevel::Ok => "работает",
            HealthLevel::Degraded => "нестабильно",
            HealthLevel::Down => "недоступно",
            HealthLevel::Unknown => "не проверено",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceHealth {
    pub id: String,
    pub title: String,
    pub level: HealthLevel,
    pub ok: usize,
    pub total: usize,
    pub avg_latency_ms: u64,
    pub last_error: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Default)]
pub struct HealthTracker {
    history: HashMap<String, VecDeque<bool>>,
    latency: HashMap<String, VecDeque<u64>>,
    errors: HashMap<String, String>,
    updated: HashMap<String, String>,
}

impl HealthTracker {
    pub fn record(&mut self, results: &[ProbeResult]) {
        let mut by_service: HashMap<&str, (usize, usize, Vec<u64>, Option<&str>)> = HashMap::new();
        for r in results {
            let e = by_service
                .entry(r.service_id.as_str())
                .or_insert((0, 0, Vec::new(), None));
            e.0 += 1;
            if r.ok {
                e.1 += 1;
                e.2.push(r.latency_ms);
            } else if e.3.is_none() {
                e.3 = r.error.as_deref();
            }
        }
        for (id, (total, ok, latencies, err)) in by_service {
            let entry = self.history.entry(id.to_string()).or_default();
            entry.push_back(ok > 0 && ok == total);
            while entry.len() > WINDOW {
                entry.pop_front();
            }
            let lat = self.latency.entry(id.to_string()).or_default();
            if let Some(avg) = average(&latencies) {
                lat.push_back(avg);
                while lat.len() > WINDOW {
                    lat.pop_front();
                }
            }
            if let Some(err) = err {
                self.errors.insert(id.to_string(), err.to_string());
            } else {
                self.errors.remove(id);
            }
            self.updated
                .insert(id.to_string(), crate::util::now_rfc3339());
        }
    }

    pub fn level(&self, id: &str) -> HealthLevel {
        let Some(hist) = self.history.get(id) else {
            return HealthLevel::Unknown;
        };
        if hist.is_empty() {
            return HealthLevel::Unknown;
        }
        let tail: Vec<bool> = hist.iter().rev().take(FAIL_STREAK).copied().collect();
        if tail.len() == FAIL_STREAK && tail.iter().all(|ok| !ok) {
            return HealthLevel::Down;
        }
        if hist.iter().rev().take(FAIL_STREAK).all(|ok| *ok) {
            return HealthLevel::Ok;
        }
        HealthLevel::Degraded
    }

    pub fn failing_services(&self) -> Vec<String> {
        self.history
            .keys()
            .filter(|id| self.level(id) == HealthLevel::Down)
            .cloned()
            .collect()
    }

    pub fn snapshot(&self) -> Vec<ServiceHealth> {
        targets::services()
            .into_iter()
            .map(|s| {
                let hist = self.history.get(s.id);
                let total = hist.map(|h| h.len()).unwrap_or(0);
                let ok = hist.map(|h| h.iter().filter(|v| **v).count()).unwrap_or(0);
                let avg = self
                    .latency
                    .get(s.id)
                    .and_then(|l| average(&l.iter().copied().collect::<Vec<_>>()))
                    .unwrap_or(0);
                ServiceHealth {
                    id: s.id.to_string(),
                    title: s.title.to_string(),
                    level: self.level(s.id),
                    ok,
                    total,
                    avg_latency_ms: avg,
                    last_error: self.errors.get(s.id).cloned(),
                    updated_at: self.updated.get(s.id).cloned(),
                }
            })
            .collect()
    }

    pub fn overall(&self) -> HealthLevel {
        let snap = self.snapshot();
        if snap.iter().all(|s| s.level == HealthLevel::Unknown) {
            return HealthLevel::Unknown;
        }
        // Один упавший сервис из двадцати - это «нестабильно», а не «всё
        // недоступно». Красный статус заслуживает критичный сервис (YouTube,
        // Telegram, ChatGPT) или массовый сбой.
        let down: Vec<&ServiceHealth> = snap
            .iter()
            .filter(|s| s.level == HealthLevel::Down)
            .collect();
        if down.is_empty() {
            if snap.iter().any(|s| s.level == HealthLevel::Degraded) {
                return HealthLevel::Degraded;
            }
            return HealthLevel::Ok;
        }
        let critical = down.iter().any(|s| {
            targets::by_id(&s.id)
                .map(|t| t.critical)
                .unwrap_or(false)
        });
        let ratio = down.len() as f32 / snap.len().max(1) as f32;
        if critical || ratio >= 0.2 {
            HealthLevel::Down
        } else {
            HealthLevel::Degraded
        }
    }

    pub fn reset(&mut self) {
        self.history.clear();
        self.latency.clear();
        self.errors.clear();
        self.updated.clear();
    }
}

fn average(values: &[u64]) -> Option<u64> {
    if values.is_empty() {
        None
    } else {
        Some(values.iter().sum::<u64>() / values.len() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hysteresis_marks_down_after_two_failures() {
        let mut t = HealthTracker::default();
        let mut r = ProbeResult {
            service_id: "youtube".into(),
            service_title: "YouTube".into(),
            target: "x".into(),
            path: crate::core::probe::ProbePath::System,
            ok: false,
            geo_blocked: false,
            latency_ms: 0,
            status: None,
            error: Some("таймаут".into()),
            at: String::new(),
        };
        t.record(std::slice::from_ref(&r));
        assert_eq!(t.level("youtube"), HealthLevel::Degraded);
        t.record(std::slice::from_ref(&r));
        assert_eq!(t.level("youtube"), HealthLevel::Down);
        r.ok = true;
        t.record(std::slice::from_ref(&r));
        assert_eq!(t.level("youtube"), HealthLevel::Degraded);
        t.record(std::slice::from_ref(&r));
        assert_eq!(t.level("youtube"), HealthLevel::Ok);
    }
}
