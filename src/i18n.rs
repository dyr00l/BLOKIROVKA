//! Полная локализация интерфейса приложения (Системный / Русский / English).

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

/// Переводит динамические и статические строки UI на английский, если активен EN.
pub fn tr_dyn(text: &str) -> Cow<'_, str> {
    if !is_en() || text.is_empty() {
        return Cow::Borrowed(text);
    }
    if let Some(exact) = translate_exact(text) {
        return Cow::Borrowed(exact);
    }

    // Короткие составные префиксы / суффиксы
    if let Some(rest) = text.strip_prefix("Включаю Zapret для ") {
        return Cow::Owned(format!("Enabling Zapret for {rest}"));
    }
    if let Some(rest) = text.strip_prefix("профиль ") {
        return Cow::Owned(format!("profile {rest}"));
    }
    if let Some(rest) = text.strip_prefix("меняет листы: ") {
        return Cow::Owned(format!("updating lists: {rest}"));
    }
    if let Some(rest) = text.strip_prefix("запускаю ") {
        return Cow::Owned(format!("starting {rest}"));
    }
    if let Some(rest) = text.strip_prefix("останавливаю ") {
        return Cow::Owned(format!("stopping {rest}"));
    }
    if let Some(rest) = text.strip_prefix("Лучший: ") {
        return Cow::Owned(format!("Best: {rest}"));
    }
    if let Some(rest) = text.strip_prefix("Подбор ") {
        return Cow::Owned(format!("Picking {rest}"));
    }
    if let Some(rest) = text.strip_prefix("рабочих: ") {
        return Cow::Owned(format!("working: {rest}"));
    }
    if let Some(rest) = text.strip_prefix("проба ") {
        return Cow::Owned(format!("probe {rest}"));
    }
    if let Some(rest) = text.strip_prefix("состояние: ") {
        let sub = translate_exact(rest).unwrap_or(rest);
        return Cow::Owned(format!("status: {sub}"));
    }
    if let Some(rest) = text.strip_prefix("конфиг: ") {
        return Cow::Owned(format!("config: {rest}"));
    }
    if let Some(rest) = text.strip_prefix("Установка · ") {
        return Cow::Owned(format!("Installing · {rest}"));
    }
    if let Some(rest) = text.strip_prefix("Проверка сервера: ") {
        return Cow::Owned(format!("Server check: {rest}"));
    }
    if let Some(rest) = text.strip_prefix("Обнаружена игра: ") {
        return Cow::Owned(format!("Game detected: {rest}"));
    }
    if let Some(rest) = text.strip_prefix("Открываю в ") {
        return Cow::Owned(format!("Opening in {rest}"));
    }
    if let Some(rest) = text.strip_prefix("Убрано из обхода: ") {
        return Cow::Owned(format!("Removed from bypass: {rest}"));
    }
    if let Some(rest) = text.strip_prefix("Импортировано правил: ") {
        return Cow::Owned(format!("Rules imported: {rest}"));
    }
    if let Some(rest) = text.strip_prefix("истекла ") {
        return Cow::Owned(format!("expired {rest}"));
    }
    if let Some(rest) = text.strip_prefix("до ") {
        return Cow::Owned(format!("until {rest}"));
    }
    if let Some(rest) = text.strip_prefix("общий статус: ") {
        return Cow::Owned(format!("overall status: {}", tr_dyn(rest)));
    }
    if let Some(rest) = text.strip_prefix("работает ") {
        return Cow::Owned(format!("{rest} working"));
    }
    if let Some(rest) = text.strip_prefix("сбоит ") {
        return Cow::Owned(format!("{rest} failing"));
    }
    if let Some(rest) = text.strip_prefix("блокировок за сеанс: ") {
        return Cow::Owned(format!("blocks this session: {rest}"));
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
    if let Some(rest) = text.strip_prefix("Доступно обновление BLOKIROVKA v") {
        return Cow::Owned(format!("BLOKIROVKA v{rest} update available"));
    }
    if let Some(rest) = text.strip_prefix("Доступно обновление Zapret (Flowseal) ") {
        return Cow::Owned(format!("Zapret (Flowseal) {rest} update available"));
    }
    if let Some(rest) = text.strip_prefix("доступна новая версия v") {
        return Cow::Owned(format!("new version v{rest} available"));
    }
    if let Some(rest) = text.strip_prefix("Загружаю обновление v") {
        return Cow::Owned(format!("Downloading update v{rest}"));
    }
    if let Some(rest) = text.strip_prefix("загружаю обновление v") {
        return Cow::Owned(format!("downloading update v{rest}"));
    }
    if let Some(rest) = text.strip_prefix("Обновление v") {
        if let Some(ver) = rest.strip_suffix(" загружено и готово к установке") {
            return Cow::Owned(format!("Update v{ver} is ready to install"));
        }
    }
    if let Some(rest) = text.strip_prefix("обновление v") {
        if let Some(ver) = rest.strip_suffix(" готово к установке") {
            return Cow::Owned(format!("update v{ver} is ready to install"));
        }
    }
    if let Some(rest) = text.strip_prefix("Ошибка загрузки v") {
        return Cow::Owned(format!("Download error v{rest}"));
    }
    if let Some(rest) = text.strip_prefix("ошибка загрузки v") {
        return Cow::Owned(format!("download error v{rest}"));
    }
    if let Some(rest) = text.strip_prefix("Не удалось запросить права: ") {
        return Cow::Owned(format!("Failed to request admin rights: {rest}"));
    }
    if let Some(rest) = text.strip_prefix("Telegram не работает: ") {
        return Cow::Owned(format!("Telegram not working: {rest}"));
    }
    if let Some(rest) = text.strip_prefix("Высокий пинг VPN (") {
        return Cow::Owned(
            rest.replace(" мс) - при сбое Auto сменит узел", " ms) - Auto will switch node on failure")
                .replace("Высокий пинг VPN (", "High VPN ping ("),
        );
    }
    if let Some(rest) = text.strip_prefix("Маршрут держит другой VPN (") {
        if let Some((vpn_name, _)) = rest.split_once(')') {
            return Cow::Owned(format!(
                "Route is held by another VPN ({vpn_name}) - disable it and reconnect here"
            ));
        }
    }
    if let Some(rest) = text.strip_prefix("Удалить категорию «") {
        let name = rest.trim_end_matches('»');
        return Cow::Owned(format!("Delete category \"{name}\""));
    }
    if let Some(rest) = text.strip_prefix("Исправить всё (") {
        return Cow::Owned(format!("Fix all ({rest}"));
    }
    if let Some(rest) = text.strip_prefix("Чиню ") {
        if let Some((name, _)) = rest.split_once(':') {
            return Cow::Owned(format!("Fixing {name}: enabling bypass and VPN"));
        }
    }
    if let Some(name) = text.strip_suffix(" не запустился") {
        return Cow::Owned(format!("{name} failed to start"));
    }
    if let Some(name) = text.strip_suffix(" не отвечает - подробности в журнале") {
        return Cow::Owned(format!("{name} is not responding - see logs for details"));
    }
    if let Some(exe) = text.strip_suffix(" добавлен в исключения VPN") {
        return Cow::Owned(format!("{exe} added to VPN bypass"));
    }
    if let Some(rest) = text.strip_prefix("Не отвечает ") {
        if let Some(names) = rest.strip_suffix(" - для таких сайтов нужна подписка VPN") {
            return Cow::Owned(format!("{names} unreachable - VPN subscription required"));
        }
        if let Some(names) = rest.strip_suffix(" - для Zapret нужны права администратора") {
            return Cow::Owned(format!("{names} unreachable - Zapret needs admin rights"));
        }
        return Cow::Owned(format!("{rest} unreachable"));
    }
    if let Some(rest) = text.strip_prefix("топ по памяти в системе (всего: ") {
        return Cow::Owned(format!("top memory processes (total: {rest}"));
    }
    if let Some(rest) = text.strip_prefix("всего ") {
        if let Some(num) = rest.strip_suffix(" МБ") {
            return Cow::Owned(format!("total {num} MB"));
        }
    }

    // Общие замены фраз и единиц измерения в динамических строках
    if text.contains("Восстановлено: ")
        || text.contains("Целей: ")
        || text.contains("Ошибок: ")
        || text.contains("Трафик: ")
        || text.contains("работают ")
        || text.contains("проверено ")
        || text.contains("проверка ")
        || text.contains("всё открывается")
        || text.contains("строк · предупреждений и ошибок:")
        || text.contains(" мс")
        || text.contains(" МБ")
        || text.contains(" ГБ")
        || text.contains(" КБ")
        || text.contains("% ЦП")
        || text.contains(" сбоит")
        || text.contains(" с назад")
        || text.contains(" мин назад")
        || text.contains(" · ")
    {
        let out = text
            .replace("Восстановлено: ", "Recovered: ")
            .replace("Целей: ", "Targets: ")
            .replace("Ошибок: ", "Errors: ")
            .replace("Трафик: ", "Traffic: ")
            .replace("работают все службы", "all services running")
            .replace("работают ", "running ")
            .replace("всё открывается", "everything opens")
            .replace("проверено ", "checked ")
            .replace("проверка ", "checked ")
            .replace(" с назад", "s ago")
            .replace(" мин назад", " min ago")
            .replace("строк · предупреждений и ошибок:", "lines · warnings & errors:")
            .replace(" сбоит", " failing")
            .replace("% ЦП", "% CPU")
            .replace(" мс", " ms")
            .replace(" МБ", " MB")
            .replace(" ГБ", " GB")
            .replace(" КБ", " KB")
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
        // Сайдбар, окно, баннеры (app.rs, runtime/types.rs)
        "Обзор" => "Overview",
        "обзор" => "overview",
        "VPN" => "VPN",
        "Zapret" => "Zapret",
        "TgWsProxy" => "TgWsProxy",
        "Диагностика" => "Diagnostics",
        "ДИАГНОСТИКА" => "DIAGNOSTICS",
        "Сервисы" => "Services",
        "сервисы" => "services",
        "СИСТЕМА" => "SYSTEM",
        "Настройки" => "Settings",
        "настройки" => "settings",
        "Журнал" => "Logs",
        "журнал" => "logs",
        "Свернуть" => "Collapse",
        "Развернуть" => "Expand",
        "Скрыть" => "Hide",
        "Выйти" => "Quit",
        "проверяю сеть…" => "checking network…",
        "Интернет недоступен" => "Internet unavailable",
        "подбираю сервер…" => "picking server…",
        "WARP забирает трафик или DNS. Выключите его - остальные сервисы продолжат работать." => "WARP intercepts traffic or DNS. Turn it off so other services work normally.",
        "Проверьте кабель, Wi-Fi и роутер." => "Check your cable, Wi-Fi and router.",
        "Попробуйте другой сервер или выключите VPN." => "Try another server or turn off VPN.",
        "Проверьте DNS или выключите WARP/VPN и повторите проверку." => "Check DNS or turn off WARP/VPN and retry.",
        "Откройте браузер и пройдите страницу входа в сеть (Wi-Fi / провайдер)." => "Open a browser and complete the network sign-in page.",
        "Роутер и локальная сеть подключены, но внешний канал не отвечает - проблема на стороне провайдера." => "Router is connected, but external internet is unreachable (ISP issue).",
        "Другой VPN (Happ и т.п.) забрал интернет себе. Кнопка «Починить» отключит его." => "Another VPN (Happ, etc.) took over the route. Fix Internet will stop it.",
        "Нажмите, чтобы проверить сеть ещё раз." => "Click to check the network again.",
        "Cloudflare WARP включён · VPN на паузе" => "Cloudflare WARP is on · VPN paused",
        "WARP забирает маршруты, и туннели конфликтуют. BLOKIROVKA не выключает WARP сама." => "WARP overrides routes and tunnels conflict. BLOKIROVKA does not disable WARP automatically.",
        "Выключить WARP" => "Turn off WARP",
        "запуск" => "starting",
        "работает" => "running",
        "остановка" => "stopping",
        "пауза" => "paused",
        "пауза (игра)" => "paused (game)",
        "не установлено" => "not installed",
        "ошибка" => "error",
        "нет связи с роутером или кабелем" => "no connection to router or cable",
        "интернет пропал из-за WARP" => "internet lost due to WARP",
        "VPN запущен, но его канал не отвечает" => "VPN is running, but its tunnel does not respond",
        "сеть есть, но DNS не отвечает" => "network is up, but DNS does not respond",
        "нужна авторизация в сети (captive-портал) или блокировка провайдера" => "network login (captive portal) or ISP block",
        "нет выхода в интернет на стороне провайдера" => "no internet access on ISP side",
        "интернет забрал себе другой VPN - выключите его или нажмите «Починить»" => "another VPN took over the route - disable it or click Fix Internet",
        "причина не определена" => "unknown cause",
        "игровой режим не активен" => "game mode inactive",

        // Обзор (home.rs)
        "Интернет под контролем" => "Internet under control",
        "Всё выключено" => "All disabled",
        "Нет доступа к сети" => "No network access",
        "Запускаю службы…" => "Starting services…",
        "Останавливаю службы…" => "Stopping services…",
        "Проверяю сеть" => "Checking network",
        "Другой VPN мешает" => "Another VPN conflicts",
        "Часть сайтов не открывается" => "Some sites fail to load",
        "Плохой VPN" => "Slow or broken VPN",
        "Всё работает" => "Everything works",
        "Работает вручную" => "Manual mode",
        "Не работает: закончилась подписка VPN" => "Not working: VPN subscription expired",
        "Смотрю, открываются ли сайты и отвечает ли DNS. Обычно пара секунд." => "Checking reachability and DNS. Usually takes a couple of seconds.",
        "Ни один сервер не отвечает - попробуйте другой VPN или подписку" => "No servers respond - try another VPN or subscription",
        "TgWsProxy не отвечает - порт занят другой программой" => "TgWsProxy not responding - port is used by another app",
        "Zapret не запустился - нужны права администратора" => "Zapret failed to start - administrator rights required",
        "VPN не работает - не добавлена подписка или сервер" => "VPN not working - no subscription or server added",
        "VPN не отвечает - ни один сервер не пропускает трафик" => "VPN not responding - no server passes traffic",
        "Telegram не работает, потому что TgWsProxy выключен" => "Telegram is unreachable because TgWsProxy is off",
        "VPN перегружен или режется (таймауты) - переключаю узел" => "VPN is overloaded or throttled - switching server",
        "VPN работает нестабильно - подбираю другой узел" => "VPN is unstable - picking another server",
        "проверка ещё не проходила" => "not checked yet",
        "WARP мешает Auto" => "WARP interferes with Auto",
        " (агрессия)" => " (aggressive)",
        "выключить" => "off",
        "включить" => "on",
        "Автоматически" => "Automatic",
        "Починить интернет" => "Fix Internet",
        "Чиню интернет…" => "Fixing Internet…",
        "Анализирую сеть, сбрасываю DNS и чиню подключение…" => "Analyzing network, flushing DNS and fixing connection…",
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
        "Повторить" => "Retry",
        "Ограниченный режим" => "Limited mode",
        "Разрешите один раз - и приложение всегда запускается с правами администратора." => "Allow once and the app will always launch as administrator.",
        "Перезапустить с правами" => "Restart as admin",
        "Подтвердите запрос UAC - права запомнятся" => "Confirm the UAC prompt to save permissions",

        // Вкладки
        "Подключение" => "Connection",
        "Маршруты" => "Routes",
        "Параметры" => "Parameters",
        "Обход" => "Bypass",
        "Домены" => "Domains",
        "Настройка" => "Setup",
        "Основное" => "General",

        // Диагностика / Сервисы / Журнал (services.rs, logs.rs)
        "Доступность сервисов и нагрузка на машину" => "Service reachability and system load",
        "Чиню сервисы: включаю обход и VPN" => "Fixing services: enabling bypass and VPN",
        "Проверить все" => "Check all",
        "Проверки идут системным путём - так же, как видит браузер. «Исправить» включает Zapret, добавляет домены в VPN и при необходимости поднимает VPN." => "Checks run through the system route, just like your browser. Fix enables Zapret, routes domains to VPN and starts VPN if needed.",
        "Хронология Auto" => "Auto Timeline",
        "Решений пока не было - Auto ничего не менял." => "No Auto actions yet.",
        "Подробности каждого шага - в журнале с фильтром «только действия Авто»." => "See full details in Logs with the \"Auto actions only\" filter.",
        "Нагрузка на систему" => "System Load",
        "обновляется каждые две секунды" => "updated every 2 seconds",
        "Процессор" => "CPU",
        "Память" => "Memory",
        "Видеокарта" => "GPU",
        "Процессы BLOKIROVKA" => "BLOKIROVKA Processes",
        "Исправить" => "Fix",
        "не проверено" => "not checked",
        "Открыть папку" => "Open folder",
        "Копировать" => "Copy",
        "Журнал скопирован" => "Logs copied",
        "Очистить" => "Clear",
        "Журнал очищен" => "Logs cleared",
        "только действия Авто" => "Auto actions only",
        "только проблемы" => "issues only",
        "подробный лог" => "verbose log",
        "прокручивать автоматически" => "auto-scroll",
        "пинг серверов" => "server ping",

        // VPN (vpn.rs)
        "Подключено" => "Connected",
        "Отключено" => "Disconnected",
        "Запускаю…" => "Starting…",
        "Останавливаю…" => "Stopping…",
        "Отключаю…" => "Disconnecting…",
        "Запуск…" => "Starting…",
        "На паузе" => "Paused",
        "Ошибка запуска" => "Start failed",
        "Запущен" => "Running",
        "Остановлен" => "Stopped",
        "Не установлен" => "Not installed",
        "Подобрать лучший" => "Pick fastest",
        "Подбираю" => "Picking",
        "Отменить" => "Cancel",
        "Отменяю подбор сервера…" => "Cancelling server pick…",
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
        "sing-box не установлен - установите его в Настройках → Компоненты" => "sing-box is not installed - install it in Settings -> Components",
        "сервер" => "server",
        "сервера" => "servers",
        "серверов" => "servers",
        "Ещё" => "More",
        "Обновить подписку" => "Update subscription",
        "Обновляю подписку…" => "Updating subscription…",
        "Проверить пинг" => "Check ping",
        "Измеряю пинг до серверов…" => "Measuring server latency…",
        "Поделиться" => "Share",
        "Ссылка подписки скопирована" => "Subscription link copied",
        "Ещё раз - удалить" => "Click again to delete",
        "Удалить подписку" => "Delete subscription",
        "Личные серверы" => "Personal servers",
        "добавлены вручную без подписки" => "added manually without subscription",
        "Отключить VPN" => "Disconnect VPN",
        "Подключить VPN" => "Connect VPN",
        "Добавьте" => "Add",
        "нет серверов" => "no servers",
        "Проверяю серверы…" => "Checking servers…",
        "Переключаю сервер…" => "Switching server…",
        "Переподключаю…" => "Reconnecting…",
        "Не отвечает" => "Not responding",
        "Открывается не всё" => "Partial access",
        "Проверяю…" => "Checking…",
        "Режим VPN обновлён" => "VPN mode updated",
        "Удалить сервер" => "Delete server",
        "Добавить подключение" => "Add connection",
        "Новый сервер или подписка" => "New server or subscription",
        "вставьте ссылку подписки, ключ (vless, hy2, wg, socks5) или .conf" => "paste subscription URL, key (vless, hy2, wg, socks5) or .conf",
        "Импорт" => "Import",
        "Из буфера" => "From clipboard",
        "Списком / .conf" => "List / .conf",
        "Обновить все" => "Update all",
        "Обновляю подписки…" => "Updating subscriptions…",
        "Ключи построчно или конфиг WireGuard / AmneziaWG (.conf)" => "Keys line by line or WireGuard / AmneziaWG config (.conf)",
        "Добавить все" => "Add all",
        "Импортирую серверы…" => "Importing servers…",
        "Исключить из VPN" => "Exclude from VPN",
        "Правила и списки" => "Rules & Lists",
        "резервная копия доменов, IP и исключений через буфер обмена" => "backup domains, IPs and exclusions via clipboard",
        "Экспорт в буфер" => "Export to clipboard",
        "Правила скопированы в буфер обмена" => "Rules copied to clipboard",
        "Импорт из буфера" => "Import from clipboard",
        "В буфере не найдена резервная копия правил" => "No rules backup found in clipboard",
        "Буфер обмена пуст или недоступен" => "Clipboard is empty or unavailable",
        "Буфер обмена пуст" => "Clipboard is empty",
        "Системный туннель TUN" => "System TUN tunnel",
        "Системный туннель TUN (нужны права администратора)" => "System TUN tunnel (admin rights required)",
        "Автоматически проверять пинг при открытии VPN" => "Auto-ping servers when opening VPN",
        "Туннель работает" => "Tunnel is active",
        "Туннель не отвечает" => "Tunnel is not responding",
        "Туннель запускается" => "Tunnel is starting",
        "VPN выключен" => "VPN is off",
        "Проверка туннеля" => "Tunnel Check",
        "Исключения программ работают только в режиме TUN с правами администратора" => "App bypass only works in TUN mode with administrator rights",
        "Исключения программ" => "App Exclusions",
        "Идут напрямую" => "Go direct",
        "Список пуст" => "List is empty",
        "Убрать исключение" => "Remove exclusion",
        "Добавить домен" => "Add domain",
        "Добавить" => "Add",
        "Домены в VPN" => "Domains in VPN",
        "Пока пусто - добавьте домен выше или включите Auto" => "Empty - add a domain above or enable Auto",
        "IP-адреса для VPN" => "IPs for VPN",
        "Убрать подсеть" => "Remove subnet",
        "Приложения в VPN" => "Apps in VPN",
        "Убрать приложение" => "Remove app",
        "Очистить весь список" => "Clear entire list",
        "Вставьте ссылку подписки или ключ" => "Paste a subscription link or key",
        "Импортирую подключение…" => "Importing connection…",
        "Нужна ссылка подписки, ключ (vless://, hy2://, wg://, socks5://) или .conf" => "Requires a subscription URL, key (vless://, hy2://, wg://, socks5://) or .conf",
        "Импортирую данные из буфера…" => "Importing from clipboard…",
        "В буфере не ссылка - текст вставлен в поле" => "Clipboard has no link - pasted into input field",

        // Zapret (zapret.rs)
        "АВТО" => "AUTO",
        "Обновить" => "Update",
        "Обновляю Zapret…" => "Updating Zapret…",
        "Отменяю подбор профиля…" => "Cancelling profile pick…",
        "Zapret: настройки сохранены" => "Zapret: settings saved",
        "Профили" => "Profiles",
        "Отключить Zapret" => "Disable Zapret",
        "Включить Zapret" => "Enable Zapret",
        "Цели не открываются" => "Targets unreachable",
        "цели не открываются" => "targets unreachable",
        "подбираю профиль…" => "picking profile…",
        "подбираю узел…" => "picking server…",
        "сервер не отвечает" => "server not responding",
        "ошибка запуска" => "start error",
        "не установлен" => "not installed",
        "Включаю VPN по требованию" => "Enabling VPN on demand",
        "Перезапускаю TgWsProxy" => "Restarting TgWsProxy",
        "Медиа TG через VPN" => "TG media via VPN",
        "Звонки TG через VPN" => "TG calls via VPN",
        "Сброс QUIC (443)" => "Drop QUIC (443)",
        "TgWsProxy включён" => "TgWsProxy enabled",
        "Быстрый Cloudflare" => "Fast Cloudflare",
        "Прочие" => "Other",
        "Подключаю…" => "Connecting…",
        "несколько через пробел или запятую" => "multiple separated by space or comma",
        "По умолчанию" => "Default",
        "Список доменов пуст - добавьте домен выше или восстановите стандартные." => "Domain list is empty - add a domain above or restore defaults.",
        "выключен" => "off",
        "включен (TCP)" => "enabled (TCP)",
        "включен (UDP)" => "enabled (UDP)",
        "включен (TCP и UDP)" => "enabled (TCP & UDP)",
        "Выкл" => "Off",
        "Только TCP" => "TCP only",
        "Только UDP" => "UDP only",
        "TCP и UDP" => "TCP & UDP",
        "Перехватываются только стандартные порты веб-трафика и голоса Discord." => "Only standard web ports and Discord voice are intercepted.",
        "Дополнительно обходятся игровые и лаунчерные TCP-порты 1024–65535." => "Also bypasses game and launcher TCP ports 1024-65535.",
        "Дополнительно перехватываются игровые UDP-порты 1024–65535." => "Also intercepts game UDP ports 1024-65535.",
        "Полный игровой режим: расширенные TCP и UDP порты 1024–65535." => "Full game mode: extended TCP and UDP ports 1024-65535.",
        "Нет" => "None",
        "По списку" => "List",
        "Любой (any)" => "Any",
        "Включить DoH (Quad9 9.9.9.9)" => "Enable DoH (Quad9 9.9.9.9)",
        "Базовый" => "Basic",
        "Полный" => "Full",
        "Обход применяется ко всем IP из полного списка ipset-all (как [loaded] у Flowseal)." => "Bypass applies to all IPs in ipset-all (same as Flowseal [loaded]).",
        "Обход применяется к любым IP без фильтрации (пустой ipset-all, как [any] у Flowseal — нужно для Fortnite)." => "Bypass applies to any IP without filtering (empty ipset-all, same as Flowseal [any] — needed for Fortnite).",
        "Обход только по доменам из списка; IP-правила не активны (как [none] у Flowseal)." => "Bypass only by domain list; IP rules disabled (same as Flowseal [none]).",
        "Только домены из списка и голосовые/медиа-порты Discord." => "Only listed domains and Discord voice/media ports.",
        "Включает расширенные подсети Discord, Cloudflare, Google, Fastly и CloudFront." => "Includes extended Discord, Cloudflare, Google, Fastly and CloudFront subnets.",
        "Применяет обход ко всем внешним TCP-подключениям (кроме локальных сетей)." => "Applies bypass to all external TCP connections (except local subnets).",
        "Для googlevideo.com: фейковый ClientHello и перестановка сегментов." => "For googlevideo.com: fake ClientHello and segment reordering.",
        "Для googlevideo.com: перестановка сегментов в ClientHello (по умолчанию у Flowseal)." => "For googlevideo.com: ClientHello segment reordering (Flowseal default).",
        "Расширенная перестановка: четыре точки разбиения вместо одной." => "Extended split: four split points instead of one.",
        "Отдельные правила для googlevideo.com отключены." => "Separate rules for googlevideo.com disabled.",
        "Блокировать QUIC (UDP 443)" => "Block QUIC (UDP 443)",
        "Включать ИИ-сервисы в список Zapret" => "Include AI services in Zapret list",
        "Закреплять ИИ-домены в hosts" => "Pin AI domains in hosts",
        "Тексты песен" => "Lyrics",
        "Поиск" => "Search",
        "Очистить поиск" => "Clear search",
        "Ничего не найдено по вашему запросу." => "Nothing found for your query.",
        "Свернуть категорию" => "Collapse category",
        "Раскрыть категорию" => "Expand category",
        "Удалить домен" => "Delete domain",

        // TgWsProxy (tgws.rs)
        "TgWsProxy: настройки сохранены" => "TgWsProxy: settings saved",
        "Отключить TgWsProxy" => "Disable TgWsProxy",
        "Включить TgWsProxy" => "Enable TgWsProxy",
        "Медиа через VPN" => "Media via VPN",
        "Ссылка прокси скопирована" => "Proxy link copied",
        "Открываю Telegram" => "Opening Telegram",
        "Свой домен Cloudflare Worker" => "Custom Cloudflare Worker domain",
        "Локальный порт прокси" => "Local proxy port",
        "Добавить в Telegram" => "Add to Telegram",
        "Экономный" => "Eco",
        "64 КБ · 2 потока" => "64 KB · 2 threads",
        "Оптимальный" => "Balanced",
        "128 КБ · 2 потока" => "128 KB · 2 threads",
        "Быстрый" => "Fast",
        "256 КБ · 4 потока" => "256 KB · 4 threads",
        "Скопировать ссылку" => "Copy link",

        // Настройки (settings.rs)
        "Язык интерфейса" => "Interface Language",
        "Системный" => "System",
        "Русский" => "Русский",
        "English" => "English",
        "Системный (Русский)" => "System (Russian)",
        "Системный (English)" => "System (English)",
        "Запуск и права" => "Startup & Permissions",
        "Выдать права администратора" => "Run as administrator",
        "Сейчас права не выданы - нажмите, чтобы выдать для работы DPI и TUN" => "Administrator rights are required for DPI bypass and TUN",
        "Запускать вместе с Windows" => "Launch with Windows",
        "Запускать сервисы:" => "Start services on launch:",
        "Последние включённые" => "Last active",
        "Включать всё" => "Start all",
        "Ничего" => "Nothing",
        "Высокий приоритет автозапуска" => "High priority autostart",
        "Высокий приоритет автозапуска установлен" => "High priority autostart enabled",
        "Включён: старт до остальных программ сразу при входе с правами" => "Enabled: starts with admin rights before other apps at logon",
        "Нужно подтвердить права администратора (UAC)" => "Administrator confirmation (UAC) required",
        "Как в Wallpaper Engine: старт при входе до очереди Windows" => "Starts at logon ahead of the standard Windows queue",
        "Отключить" => "Disable",
        "Дать разрешение" => "Grant rights",
        "Высокий приоритет" => "High priority",
        "Сворачивать в трей вместо закрытия" => "Minimize to tray instead of closing",
        "Автоматический режим" => "Automatic mode",
        "Чистка списков" => "Auto-clean lists",
        "Не пользовались" => "Unused for",
        "Авто" => "Auto",
        "Zapret (обход DPI)" => "Zapret (DPI bypass)",
        "Закрыть BLOKIROVKA" => "Quit BLOKIROVKA",
        "Горячие клавиши" => "Hotkeys",
        "Глобальные горячие клавиши" => "Global hotkeys",
        "Работают в фоне, даже когда окно свёрнуто в трей или не в фокусе" => "Work in the background even when minimized to tray or unfocused",
        "Показать / скрыть окно" => "Show / hide window",
        "Нажмите клавиши..." => "Press keys...",
        "Не назначено" => "Not set",
        "Сбросить все" => "Reset all",
        "1 день" => "1 day",
        "3 дня" => "3 days",
        "7 дней" => "7 days",
        "14 дней" => "14 days",
        "Никогда" => "Never",
        "Режим Автоматически" => "Automatic Mode",
        "Интервал проверок" => "Check interval",
        "15 сек" => "15 sec",
        "30 сек" => "30 sec",
        "1 мин" => "1 min",
        "2 мин" => "2 min",
        "Игровой режим" => "Game mode",
        "Не тревожит во время игры" => "Quiet during games",
        "Отключать VPN во время игры (только Zapret)" => "Disable VPN during games (Zapret only)",
        "Отключать WinDivert во время игры" => "Disable WinDivert during games",
        "Защита от вылетов античита (EAC/BattlEye) и скачков пинга" => "Protects against anti-cheat crashes (EAC/BattlEye) and ping spikes",
        "sing-box (ядро VPN)" => "sing-box (VPN core)",
        "Установить / обновить" => "Install / update",
        "Папка данных" => "Data folder",
        "Открыть журнал" => "Open logs",
        "Скрыть пути" => "Hide paths",
        "Дополнительно" => "Advanced",
        "Проверять обновления sing-box при запуске" => "Check sing-box updates on startup",
        "текущая установленная версия" => "currently installed version",
        "Версия и обновления" => "Version & Updates",
        "Проверить обновления" => "Check for updates",
        "Проверяю наличие обновлений…" => "Checking for updates…",
        "Обновить сейчас" => "Update now",
        "Установлена последняя версия" => "Latest version installed",
        "Очистить журнал" => "Clear logs",
        "Открыть папку логов" => "Open logs folder",
        "Сохранить" => "Save",
        "Отмена" => "Cancel",

        _ => return None,
    })
}

/// Переводит системные записи журнала событий на английский, когда выбран EN.
pub fn tr_log(text: &str) -> String {
    if !is_en() {
        return text.to_string();
    }
    let direct = tr_dyn(text);
    if direct.as_ref() != text {
        return direct.into_owned();
    }
    let mut out = text.to_string();
    const PAIRS: &[(&str, &str)] = &[
        ("сенсор блокировок запущен", "block sensor started"),
        ("сенсор блокировок остановлен", "block sensor stopped"),
        ("сенсор не запустился:", "sensor failed to start:"),
        ("нет ответа от сервера", "server timeout"),
        ("RST после запроса", "RST after request"),
        ("тишина", "silence"),
        ("добавлен в Zapret", "added to Zapret"),
        ("авто-добавлены домены в Zapret", "auto-added domains to Zapret"),
        ("включаю Zapret по требованию", "enabling Zapret on demand"),
        ("включаю Zapret", "enabling Zapret"),
        ("включаю VPN по требованию", "enabling VPN on demand"),
        ("Zapret не пробил - перенесён в VPN", "Zapret bypassed failed - moved to VPN"),
        ("Zapret не помог, а VPN-серверов нет", "Zapret failed and no VPN servers configured"),
        ("обнаружен ", "detected "),
        ("sing-box запущен", "sing-box started"),
        ("запущен sing-box", "sing-box started"),
        ("раздельный туннель", "split tunnel"),
        ("весь трафик", "full tunnel"),
        ("локальный прокси", "local proxy"),
        ("TgWsProxy запущен", "TgWsProxy started"),
        ("TgWsProxy остановлен", "TgWsProxy stopped"),
        ("выбран лучший профиль", "best profile selected"),
        ("выбран лучший сервер", "best server selected"),
        ("выбран профиль", "profile selected"),
        ("профиль ", "profile "),
        ("подбираю профиль", "picking profile"),
        ("подбираю лучший", "picking fastest"),
        ("цели не открываются", "targets unreachable"),
        ("цели открываются", "targets reachable"),
        ("проверка обновлений", "checking updates"),
        ("обновлений нет", "no updates"),
        ("доступно обновление", "update available"),
        ("разрешены конфликты правил", "rule conflicts resolved"),
        ("сохранено", "saved"),
        ("сокет сброшен", "socket reset"),
        ("с ", "s "),
        ("мс", "ms"),
    ];
    for (ru, en) in PAIRS {
        if out.contains(ru) {
            out = out.replace(ru, en);
        }
    }
    out
}
