//! Ядро MTProto-прокси поверх WebSocket (вендор TgWsProxy+ от T1REI, MIT).
//!
//! Здесь только сеть и протокол. Трей, WebView2, CLI и автообновление
//! из upstream удалены: BLOKIROVKA запускает прокси у себя в процессе.

pub mod config;
pub mod crypto;
pub mod fake_tls;
pub mod framing;
pub mod h2_channel;
pub mod h2_pool;
pub mod h2_transport;
pub mod logging;
pub mod network;
pub mod performance;
pub mod pool;
pub mod routing;
pub mod server;
pub mod stats;

pub const NAME: &str = "TgWsProxy+";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const AUTHOR: &str = "T1REI";
