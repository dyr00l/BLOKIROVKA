//! Внешние сетевые компоненты (sing-box) и встроенные движки.
//! Telegram-прокси и обход DPI работают в нашем процессе.

pub mod dpi_native;
pub mod download;
pub mod process;
pub mod singbox;
pub mod subscription;
pub mod tgws;
pub mod tgws_native;
pub mod vpn_native;
