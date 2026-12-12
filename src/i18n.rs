//! Локализация интерфейса приложения (Системный / Русский / English).

use std::borrow::Cow;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

use crate::core::config::Language;

static ACTIVE_LANG: AtomicU8 = AtomicU8::new(0); // 0 = Ru, 1 = En
static SYS_RUSSIAN: OnceLock<bool> = OnceLock::new();

pub fn system_is_russian() -> bool {
    *SYS_RUSSIAN.get_or_init(crate::platform::winapi::is_system_russian)
}

pub fn set(lang: Language) {
    let en = match lang {
        Language::System => !system_is_russian(),
        Language::Ru => false,
        Language::En => true,
    };
    ACTIVE_LANG.store(if en { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn is_en() -> bool {
    ACTIVE_LANG.load(Ordering::Relaxed) == 1
}

/// Переводит статическую русскую строку интерфейса, если активен английский язык.
pub fn tr(ru: &'static str) -> &'static str {
    if !is_en() {
        return ru;
    }
    translate_exact(ru).unwrap_or(ru)
}

/// Переводит строку (в т.ч. динамическую с префиксами вроде «профиль …», «Трафик: …»).
pub fn tr_dyn(text: &str) -> Cow<'_, str> {
    if !is_en() || text.is_empty() {
        return Cow::Borrowed(text);
    }
    if let Some(exact) = translate_exact(text) {
        return Cow::Borrowed(exact);
    }
    if let Some(rest) = text.strip_prefix("профиль ") {
        return Cow::Owned(format!("profile {rest}"));
    }
    if let Some(rest) = text.strip_prefix("меняет листы: ") {
        return Cow::Owned(format!("updating lists: {rest}"));
    }
    if let Some(rest) = text.strip_prefix("Системный (") {
        let inner = rest.trim_end_matches(')');
        let en_inner = match inner {
            "Русский" => "Russian",
            "English" => "English",
            other => other,
        };
        return Cow::Owned(format!("System ({en_inner})"));
    }
    if text.contains("Восстановлено: ")
        || text.contains("Целей: ")
        || text.contains("Ошибок: ")
        || text.contains("Трафик: ")
    {
        let out = text
            .replace("Восстановлено: ", "Recovered: ")
            .replace("Целей: ", "Targets: ")
            .replace("Ошибок: ", "Errors: ")
            .replace("Трафик: ", "Traffic: ");
        return Cow::Owned(out);
    }
    if let Some(rest) = text.strip_prefix("Доступно обновление BLOKIROVKA v") {
        return Cow::Owned(format!("BLOKIROVKA v{rest} update available"));
    }
    if let Some(rest) = text.strip_prefix("Загружаю обновление v") {
        return Cow::Owned(format!("Downloading update v{rest}"));
    }
    if let Some(rest) = text.strip_prefix("Обновление v") {
        if let Some(ver) = rest.strip_suffix(" загружено и готово к установке") {
            return Cow::Owned(format!("Update v{ver} is ready to install"));
        }
    }
    if text.contains(" · ") {
        let out = text
            .replace("работают все службы", "all services running")
            .replace("проверено ", "checked ")
            .replace(" с назад", "s ago")
            .replace(" серверов", " servers")
            .replace(" сервера", " servers")
            .replace(" сервер", " server")
            .replace(" до ", " exp. ");
        if out != text {
            return Cow::Owned(out);
        }
    }
    Cow::Borrowed(text)
}

fn translate_exact(s: &str) -> Option<&'static str> {
    Some(match s {
        // Сайдбар и общие
        "Обзор" => "Overview",
        "VPN" => "VPN",
        "Zapret" => "Zapret",
        "TgWsProxy" => "TgWsProxy",
        "Диагностика" => "Diagnostics",
        "Настройки" => "Settings",
        "Журнал" => "Logs",
        "Свернуть" => "Collapse",
        "Развернуть" => "Expand",
        "Скрыть" => "Hide",
        "Выйти" => "Quit",

        // Обзор (home.rs)
        "Интернет под контролем" => "Internet under control",
        "Всё выключено" => "All disabled",
        "Нет доступа к сети" => "No network access",
        "Запускаю службы…" => "Starting services…",
        "Останавливаю службы…" => "Stopping services…",
        "Автоматически" => "Automatic",
        "Починить интернет" => "Fix Internet",
        "Чиню интернет…" => "Fixing Internet…",
        "Добавьте VPN" => "Add VPN",
        "выключено" => "off",
        "запуск…" => "starting…",
        "проверяю…" => "checking…",
        "переключаю сервер…" => "switching server…",
        "проверяю серверы…" => "checking servers…",
        "переподключаю…" => "reconnecting…",
        "VPN не работает" => "VPN not working",
        "открывается не всё" => "partial access",
        "не отвечает" => "not responding",
        "мешает другой VPN" => "another VPN conflicts",
        "включи нужные службы или Автоматически" => "enable needed services or Automatic",
        "работают все службы" => "all services running",
        "Загрузить" => "Download",
        "Загружаю обновление…" => "Downloading update…",
        "Перезагрузить" => "Restart",

        // Вкладки
        "Подключение" => "Connection",
        "Маршруты" => "Routes",
        "Параметры" => "Parameters",
        "Обход" => "Bypass",
        "Домены" => "Domains",
        "Настройка" => "Setup",
        "Основное" => "General",

        // Статусы карточек
        "Подключено" => "Connected",
        "Отключено" => "Disconnected",
        "Запускаю…" => "Starting…",
        "Останавливаю…" => "Stopping…",
        "На паузе" => "Paused",
        "Ошибка запуска" => "Start failed",
        "Запущен" => "Running",
        "Остановлен" => "Stopped",
        "Не установлен" => "Not installed",
        "Подобрать лучший" => "Pick fastest",
        "Добавить подписку" => "Add subscription",
        "Из буфера обмена" => "From clipboard",
        "Показать рабочие" => "Show working",
        "Показать все" => "Show all",
        "Раздельный" => "Split",
        "Только нужные сайты" => "Only selected sites",
        "Весь трафик" => "Full tunnel",
        "Весь компьютер через VPN" => "Entire PC via VPN",
        "Локальный прокси" => "Local proxy",
        "Только настроенные программы" => "Configured apps only",
        "Добавить в Telegram" => "Add to Telegram",
        "Экономный" => "Eco",
        "64 КБ · 2 потока" => "64 KB · 2 threads",
        "Оптимальный" => "Balanced",
        "128 КБ · 2 потока" => "128 KB · 2 threads",
        "Быстрый" => "Fast",
        "256 КБ · 4 потока" => "256 KB · 4 threads",
        "Скопировать ссылку" => "Copy link",

        // Настройки (settings.rs)
        "Язык интерфейса" => "Interface language",
        "Системный" => "System",
        "Русский" => "Русский",
        "English" => "English",
        "Запуск и права" => "Startup & Permissions",
        "Выдать права администратора" => "Run as administrator",
        "Сейчас права не выданы - нажмите, чтобы выдать для работы DPI и TUN" => "Administrator rights are required for DPI bypass and TUN",
        "Запускать вместе с Windows" => "Launch with Windows",
        "Запускать сервисы:" => "Start services on launch:",
        "Последние включённые" => "Last active",
        "Включать всё" => "Start all",
        "Ничего" => "Nothing",
        "Высокий приоритет автозапуска" => "High priority autostart",
        "Сворачивать в трей вместо закрытия" => "Minimize to tray instead of closing",
        "Автоматический режим" => "Automatic mode",
        "Игровой режим" => "Game mode",
        "Версия и обновления" => "Version & Updates",
        "Проверить обновления" => "Check for updates",
        "Обновить сейчас" => "Update now",
        "Установлена последняя версия" => "Latest version installed",
        "Очистить журнал" => "Clear logs",
        "Открыть папку логов" => "Open logs folder",
        "Сохранить" => "Save",
        "Отмена" => "Cancel",
        _ => return None,
    })
}
