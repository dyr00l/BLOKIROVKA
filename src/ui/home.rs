//! Главный экран: состояние сети, три подсистемы, Auto и «Починить интернет».
//!
//! Композиция - как на студийном сайте: крупная строка состояния, под ней три
//! карточки и мягкое свечение вместо фона. Раскладка фиксированная,
//! поэтому экран не «дышит» при переключениях.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::core::health::HealthLevel;
use crate::core::runtime::{AppUpdateState, Command, SubState};
use crate::theme;

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;

    if !s.admin {
        admin_banner(ui, ctx);
        ui.add_space(14.0);
    }

    if let Some(upd) = s.app_update.clone() {
        app_update_banner(ui, ctx, upd);
        ui.add_space(14.0);
    }

    hero(ui, ctx);
    ui.add_space(14.0);
    overview(ui, ctx);

    if s.install.is_some() {
        ui.add_space(14.0);
        install_card(ui, ctx);
    }
}

// ─────────────────────────────────────── заголовок

fn app_update_banner(ui: &mut egui::Ui, ctx: &mut UiCtx, upd: AppUpdateState) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            match &upd {
                AppUpdateState::Available { version, .. } => {
                    ui.label(
                        egui::RichText::new(crate::i18n::tr_dyn(&format!("Доступно обновление BLOKIROVKA v{version}")).into_owned())
                            .font(theme::semibold(14.0))
                            .color(theme::text()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if action_button(ui, "Загрузить", theme::accent(), true) {
                            ctx.send(Command::DownloadAppUpdate);
                            ctx.toast("Загружаю обновление…");
                        }
                    });
                }
                AppUpdateState::Downloading { version, pct } => {
                    ui.label(
                        egui::RichText::new(format!(
                            "Загружаю обновление v{version}… {pct}%"
                        ))
                        .font(theme::semibold(14.0))
                        .color(theme::text()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let bar = egui::ProgressBar::new(*pct as f32 / 100.0)
                            .desired_width(140.0)
                            .fill(theme::accent());
                        ui.add(bar);
                    });
                }
                AppUpdateState::ReadyToRestart { version, .. } => {
                    ui.label(
                        egui::RichText::new(format!(
                            "Обновление v{version} загружено и готово к установке"
                        ))
                        .font(theme::semibold(14.0))
                        .color(theme::accent()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if action_button(ui, "Перезагрузить", theme::accent(), true) {
                            ctx.send(Command::RestartForAppUpdate);
                        }
                    });
                }
                AppUpdateState::Failed { version, error, .. } => {
                    ui.label(
                        egui::RichText::new(crate::i18n::tr_dyn(&format!("Ошибка загрузки v{version}: {error}")).into_owned())
                            .size(13.0)
                            .color(theme::danger()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if action_button(ui, "Повторить", theme::warn(), true) {
                            ctx.send(Command::DownloadAppUpdate);
                        }
                    });
                }
            }
        });
    });
}

fn sub_expired_or_exhausted(s: &crate::core::runtime::Snapshot) -> bool {
    if s.proxy_ok != Some(false) {
        return false;
    }
    let enabled: Vec<_> = s.subscriptions.iter().filter(|sub| sub.enabled).collect();
    if enabled.is_empty() {
        return false;
    }
    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    enabled.iter().all(|sub| {
        let over_quota = sub.total > 0 && sub.upload.saturating_add(sub.download) >= sub.total;
        let expired = sub.expire_unix > 0 && now_unix >= sub.expire_unix;
        over_quota || expired
    })
}

fn service_matches_open_app_or_sensor(
    s: &crate::core::runtime::Snapshot,
    svc: &crate::core::health::ServiceHealth,
) -> bool {
    if svc.id == "telegram" {
        return s.running_apps.telegram
            && s.tg.state != SubState::Running
            && s.proxy_ok != Some(true);
    }
    if svc.id == "discord" {
        return s.running_apps.discord && s.proxy_ok != Some(true);
    }
    if s.proxy_ok == Some(true) {
        return false;
    }

    // Не пугаем пользователя сбоями сервисов, если он их не открывал,
    // а VPN-сервисами - когда сам VPN выключен.
    let domain_hint = match svc.id.as_str() {
        "youtube" => &["youtube.com", "youtu.be", "googlevideo.com"][..],
        "soundcloud" => &["soundcloud.com", "sndcdn.com"][..],
        "twitch" => &["twitch.tv", "ttvnw.net"][..],
        "reddit" => &["reddit.com", "redd.it"][..],
        "chatgpt" => &["chatgpt.com", "openai.com", "oaistatic.com"][..],
        "spotify" => &["spotify.com", "open.spotify.com", "scdn.co"][..],
        "gemini" => &["gemini.google.com", "aistudio.google.com"][..],
        "claude" => &["claude.ai", "claude.com"][..],
        "grok" => &["grok.com", "x.com"][..],
        "copilot" => &["copilot.microsoft.com"][..],
        "instagram" => &["instagram.com"][..],
        "netflix" => &["netflix.com", "nflxvideo.net"][..],
        _ => &[][..],
    };
    let in_sensor = s
        .recent_sensor_blocks
        .iter()
        .any(|d| domain_hint.iter().any(|h| d == *h || d.ends_with(&format!(".{h}"))));

    if matches!(svc.id.as_str(), "youtube" | "soundcloud" | "twitch" | "reddit") {
        return s.running_apps.browser && in_sensor && (s.want_dpi || s.auto);
    }

    // Сервисы, требующие VPN: показываем на главном экране только если
    // VPN действительно включён/работает И пользователь сейчас пользуется сервисом.
    let vpn_running = s.want_vpn && s.vpn.state == SubState::Running;
    if !vpn_running {
        return false;
    }
    let app_or_browser_open = s.running_apps.browser || svc.id == "spotify";
    app_or_browser_open && in_sensor
}

fn hero(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let width = ui.available_width();
    let height = 108.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    // Без жёсткого прямоугольного clip_rect по границе hero: свечение
    // плавно растворяется в холсте и не даёт прямоугольных срезов за текстом.
    let painter = ui.painter();

    aura(
        painter,
        egui::pos2(rect.right() - width * 0.18, rect.top() + 8.0),
        260.0,
        theme::accent(),
    );

    let danger = !s.online && s.cause.is_some();
    let any_on = s.want_vpn || s.want_dpi || s.want_tg;
    let first_probe = s.probing && s.health == HealthLevel::Unknown;
    let sub_ended = sub_expired_or_exhausted(s);
    let relevant_down: Vec<&str> = s
        .services
        .iter()
        .filter(|x| x.level == HealthLevel::Down && service_matches_open_app_or_sensor(s, x))
        // Telegram не считаем «неработающим», пока TgWsProxy выключен сам:
        // ошибка - это когда включён и не работает.
        .filter(|x| !(x.title == "Telegram" && s.tg.state == SubState::Off))
        .map(|x| x.title.as_str())
        .collect();
    let vpn_dead = s.want_vpn && s.vpn.state == SubState::Running && s.proxy_ok == Some(false);
    // Чужой VPN (Happ, WireGuard...) забрал маршрут по умолчанию - наш трафик
    // до узла не дойдёт. Говорим прямо, а не «Работает вручную».
    let vpn_foreign = s.want_vpn
        && s.vpn.state == SubState::Running
        && s.foreign_vpn.is_some();
    let vpn_bad = s.want_vpn
        && s.vpn.state == SubState::Running
        && !vpn_dead
        && (s.vpn_dial_errors >= 2
            || s.active_vpn_ping_ms.map(|p| p > 380).unwrap_or(false));
    let broken = (!relevant_down.is_empty() && (any_on || !s.recent_sensor_blocks.is_empty()))
        || vpn_dead
        || vpn_foreign
        || (sub_ended && !s.recent_sensor_blocks.is_empty());

    let failed = [
        ("VPN", &s.vpn),
        ("Zapret", &s.dpi),
        ("TgWsProxy", &s.tg),
    ]
    .into_iter()
    .find(|(_, sub)| sub.state == SubState::Error);
    let headline = if danger {
        "Нет доступа к сети".to_string()
    } else if first_probe {
        "Проверяю сеть".to_string()
    } else if s.vpn.state == SubState::Error {
        "VPN не работает".to_string()
    } else if let Some((name, _)) = failed {
        format!("{name} не запустился")
    } else if vpn_foreign {
        "Другой VPN мешает".to_string()
    } else if broken {
        "Часть сайтов не открывается".to_string()
    } else if vpn_bad {
        "Плохой VPN".to_string()
    } else if s.auto {
        "Интернет под контролем".to_string()
    } else if !any_on {
        if s.online {
            "Всё работает".to_string()
        } else {
            "Всё выключено".to_string()
        }
    } else {
        "Работает вручную".to_string()
    };
    painter.text(
        egui::pos2(rect.left(), rect.top() + 10.0),
        egui::Align2::LEFT_TOP,
        crate::i18n::tr_dyn(&headline),
        theme::display(40.0),
        theme::text(),
    );

    let mut active_names: Vec<&'static str> = Vec::with_capacity(3);
    for (label, state) in [
        ("VPN", s.vpn.state),
        ("Zapret", s.dpi.state),
        ("TgWsProxy", s.tg.state),
    ] {
        if !matches!(
            state,
            SubState::Off | SubState::Error | SubState::NotInstalled
        ) {
            active_names.push(label);
        }
    }
    let show_probe_spin = !danger && !broken && !vpn_bad && failed.is_none() && s.probing;
    let sub = if let Some(cause) = s.cause.filter(|_| !s.online) {
        if sub_ended && cause == crate::core::runtime::NetCause::Vpn {
            "Не работает: закончилась подписка VPN".to_string()
        } else {
            cause.text().to_string()
        }
    } else if first_probe {
        "Смотрю, открываются ли сайты и отвечает ли DNS. Обычно пара секунд.".to_string()
    } else if let Some((name, sub_state)) = failed {
        let low = sub_state.detail.to_lowercase();
        if name == "VPN" {
            "Ни один сервер не отвечает - попробуйте другой VPN или подписку".to_string()
        } else if name == "TgWsProxy" && (low.contains("10048") || low.contains("listen")) {
            "TgWsProxy не отвечает - порт занят другой программой".to_string()
        } else if name == "Zapret" && !s.admin {
            "Zapret не запустился - нужны права администратора".to_string()
        } else {
            format!("{name} не отвечает - подробности в журнале")
        }
    } else if sub_ended && (s.want_vpn || !relevant_down.is_empty()) {
        "Не работает: закончилась подписка VPN".to_string()
    } else if vpn_foreign {
        format!(
            "Маршрут держит другой VPN ({}) - выключите его и переподключите VPN здесь",
            s.foreign_vpn.clone().unwrap_or_default()
        )
    } else if vpn_dead {
        if s.servers.is_empty() {
            "VPN не работает - не добавлена подписка или сервер".to_string()
        } else {
            "VPN не отвечает - ни один сервер не пропускает трафик".to_string()
        }
    } else if !relevant_down.is_empty() && broken {
        let names = relevant_down
            .iter()
            .take(3)
            .copied()
            .collect::<Vec<_>>()
            .join(", ");
        // Telegram списываем не на «сеть», а на состояние TgWsProxy: если он
        // выключен - так и пишем, если упал - называем причину.
        if names.contains("Telegram") && s.tg.state == SubState::Off {
            "Telegram не работает, потому что TgWsProxy выключен".to_string()
        } else if names.contains("Telegram") && s.tg.state == SubState::Error {
            format!("Telegram не работает: {}", s.tg.detail)
        } else if s.servers.is_empty() {
            format!("Не отвечает {names} - для таких сайтов нужна подписка VPN")
        } else if !s.admin && !s.want_dpi {
            format!("Не отвечает {names} - для Zapret нужны права администратора")
        } else {
            format!("Не отвечает {names}")
        }
    } else if vpn_bad {
        if s.vpn_dial_errors >= 2 {
            "VPN перегружен или режется (таймауты) - переключаю узел".to_string()
        } else if let Some(ms) = s.active_vpn_ping_ms {
            format!("Высокий пинг VPN ({ms} мс) - при сбое Auto сменит узел")
        } else {
            "VPN работает нестабильно - подбираю другой узел".to_string()
        }
    } else {
        let mut next_tick_ms: Option<u64> = None;
        let checked = if s.probing {
            "проверяю…".to_string()
        } else if let Some(at) = s.last_probe_at {
            let elapsed = at.elapsed();
            let secs = elapsed.as_secs();
            if secs < 60 {
                let rem = 1000u64.saturating_sub(elapsed.subsec_millis() as u64).clamp(40, 1000);
                next_tick_ms = Some(rem);
                format!("проверено {secs} с назад")
            } else {
                format!("проверено {} мин назад", secs / 60)
            }
        } else {
            match s.last_probe_secs {
                Some(secs) if secs < 60 => format!("проверено {secs} с назад"),
                Some(secs) => format!("проверено {} мин назад", secs / 60),
                None => "проверка ещё не проходила".to_string(),
            }
        };
        if let Some(ms) = next_tick_ms {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(ms));
        }
        if !active_names.is_empty() {
            let all_ok = !s.want_vpn || s.vpn.state == crate::core::runtime::SubState::Running;
            let all_ok = all_ok
                && (!s.want_dpi
                    || (s.dpi.state == crate::core::runtime::SubState::Running
                        && s.dpi_verified == Some(true)));
            let all_ok = all_ok && (!s.want_tg || s.tg.state == crate::core::runtime::SubState::Running);
            if all_ok {
                format!("работают все службы    {checked}")
            } else {
                format!("работают {}    {checked}", active_names.join(", "))
            }
        } else {
            format!("всё открывается    {checked}")
        }
    };
    let sub_color = if danger || broken || vpn_bad || failed.is_some() {
        if danger { theme::danger() } else { theme::warn() }
    } else {
        theme::text_faint()
    };
    let sub_tr = crate::i18n::tr_dyn(&sub);
    let sub_text = crate::util::clamp_text(sub_tr.as_ref(), 110);
    let sub_galley = painter.layout_no_wrap(sub_text, egui::FontId::proportional(12.5), sub_color);
    let sub_pos = egui::pos2(rect.left(), rect.top() + 66.0);
    let sub_w = sub_galley.size().x;
    let sub_h = sub_galley.size().y;
    painter.galley(sub_pos, sub_galley, sub_color);
    if show_probe_spin {
        let spin_rect = egui::Rect::from_center_size(
            egui::pos2(sub_pos.x + sub_w + 13.0, sub_pos.y + sub_h * 0.5),
            egui::vec2(12.0, 12.0),
        );
        crate::ui::widgets::draw_spinner(
            painter,
            spin_rect,
            theme::accent(),
            ui.input(|i| i.time) as f32,
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }
}

// ─────────────────────────────────────── карточки подсистем

const CARD_H: f32 = 112.0;
const AUTO_H: f32 = 40.0;
/// Воздух между карточками и пилюлей Auto. Линии-ветви убраны: они читались
/// как схема и не нравились никому из смотревших.
const AUTO_GAP: f32 = 34.0;
const REPAIR_H: f32 = 40.0;

fn overview(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let width = ui.available_width();
    let s = ctx.snap;

    let total_h = CARD_H + AUTO_GAP + AUTO_H + 34.0;
    let (area, _) = ui.allocate_exact_size(egui::vec2(width, total_h), egui::Sense::hover());

    let gap = 16.0;
    let card_w = ((width - gap * 2.0) / 3.0).max(180.0);
    let group_w = card_w * 3.0 + gap * 2.0;
    let cards_left = area.left() + ((width - group_w) * 0.5).max(0.0);
    let cards_top = area.top();
    let auto_top = cards_top + CARD_H + AUTO_GAP;
    let auto_w = 218.0_f32.min(width * 0.7);
    let auto_rect = egui::Rect::from_center_size(
        egui::pos2(area.center().x, auto_top + AUTO_H * 0.5),
        egui::vec2(auto_w, AUTO_H),
    );

    let auto = s.auto;
    let entries = [
        CardSpec {
            active: s.vpn.state == SubState::Running,
            want_on: s.want_vpn,
            // Красный - VPN поднят, но трафик не идёт (мёртвый узел, чужой
            // VPN), жёлтый - идёт запуск или пересадка, зелёный - работает.
            // Зелёный - только когда пробы подтвердили трафик. sing-box жив,
            // но не проверён - жёлтый «проверяю…», узел мёртв - красный.
            state: if s.want_vpn
                && (s.vpn_switching || s.vpn_searching || s.vpn_reconnecting)
            {
                SubState::Starting
            } else if s.want_vpn
                && s.vpn.state == SubState::Running
                && !s.vpn_switching
                && !s.vpn_searching
                && (s.foreign_vpn.is_some() || s.proxy_ok == Some(false))
            {
                SubState::Error
            } else if s.want_vpn
                && s.vpn.state == SubState::Running
                && s.proxy_ok != Some(true)
            {
                SubState::Starting
            } else if s.want_vpn
                && s.vpn.state == SubState::Running
                && s.vpn_partial
            {
                // Узел жив, но часть сайтов через него не открывается.
                SubState::Paused
            } else if s.want_vpn || matches!(s.vpn.state, SubState::Stopping | SubState::Error) {
                s.vpn.state
            } else {
                SubState::Off
            },
            switching: s.vpn_switching || s.vpn_searching || s.vpn_reconnecting,
            warn: s.vpn_switching || s.vpn_searching || s.vpn_reconnecting,
            icon: Icon::Globe,
            title: "VPN",
            detail: if s.vpn_switching {
                "переключаю сервер…".to_string()
            } else if s.vpn_searching {
                "проверяю серверы…".to_string()
            } else if s.vpn_reconnecting {
                "переподключаю…".to_string()
            } else if s.vpn.state == SubState::Error {
                "VPN не работает".to_string()
            } else if s.vpn_partial {
                "открывается не всё".to_string()
            } else if s.want_vpn
                && s.vpn.state == SubState::Running
                && (s.foreign_vpn.is_some() || s.proxy_ok == Some(false))
            {
                "не отвечает".to_string()
            } else if s.want_vpn
                && s.vpn.state == SubState::Running
                && s.proxy_ok != Some(true)
            {
                "проверяю…".to_string()
            } else if s.vpn.state == SubState::Starting {
                if s.vpn_first_start {
                    "запуск…".to_string()
                } else {
                    "переподключаю…".to_string()
                }
            } else if s.foreign_vpn.is_some() {
                "мешает другой VPN".to_string()
            } else if s.servers.is_empty() {
                "Добавьте VPN".to_string()
            } else {
                s.vpn.detail.clone()
            },
        },
        CardSpec {
            active: s.dpi.state == SubState::Running
                && s.dpi_switching.is_none()
                && s.dpi_verified == Some(true),
            want_on: s.want_dpi,
            state: if s.want_dpi {
                if s.dpi_switching.is_some()
                    || (s.dpi.state == SubState::Running && s.dpi_verified.is_none())
                {
                    SubState::Starting
                } else {
                    s.dpi.state
                }
            } else if matches!(s.dpi.state, SubState::Stopping | SubState::Error | SubState::Paused)
            {
                s.dpi.state
            } else {
                SubState::Off
            },
            switching: s.want_dpi && s.dpi_switching.is_some(),
            warn: false,
            icon: Icon::Shield,
            title: "Zapret",
            detail: if let Some(sw) = &s.dpi_switching {
                sw.clone()
            } else {
                s.dpi.detail.clone()
            },
        },
        CardSpec {
            active: s.tg.state == SubState::Running,
            want_on: s.want_tg,
            state: if s.want_tg || matches!(s.tg.state, SubState::Stopping | SubState::Error) {
                s.tg.state
            } else {
                SubState::Off
            },
            switching: false,
            warn: false,
            icon: Icon::Link,
            title: "TgWsProxy",
            detail: s.tg.detail.clone(),
        },
    ];

    for (index, spec) in entries.iter().enumerate() {
        let left = cards_left + index as f32 * (card_w + gap);
        let rect = egui::Rect::from_min_size(
            egui::pos2(left, cards_top),
            egui::vec2(card_w, CARD_H),
        );
        let resp = draw_card(ui, rect, spec, auto);
        if resp.clicked() {
            match spec.title {
                "VPN" => ctx.send(Command::SetVpn(!spec.want_on)),
                "Zapret" => ctx.send(Command::SetDpi(!spec.want_on)),
                _ => ctx.send(Command::SetTg(!spec.want_on)),
            }
        } else if resp.secondary_clicked() {
            match spec.title {
                "VPN" => ctx.go(super::Screen::Vpn),
                "Zapret" => ctx.go(super::Screen::Zapret),
                _ => ctx.go(super::Screen::Tgws),
            }
        }
    }

    // Прямоугольная плашка статуса плавно выезжает вниз из-под «Автоматически»
    // и задвигается обратно после завершения действия.
    let notice = if s.auto && s.warp_connected && s.warp_proxy.is_none() {
        Some(("WARP мешает Auto".to_string(), theme::warn()))
    } else {
        s.auto_action
            .as_ref()
            .map(|a| (a.replace('-', "").trim().to_string(), theme::text_dim()))
    };
    let notice_id = ui.id().with("auto_notice_cache");
    if let Some((ref text, color)) = notice {
        ui.ctx().data_mut(|d| {
            d.insert_temp(notice_id, (text.clone(), color));
        });
    }
    let slide_t = ui.ctx().animate_bool_with_time(
        ui.id().with("auto_notice_vis"),
        notice.is_some(),
        0.24,
    );
    if slide_t > 0.01 {
        let ease = slide_t * slide_t * (3.0 - 2.0 * slide_t);
        let cached: Option<(String, egui::Color32)> = notice.or_else(|| {
            ui.ctx().data(|d| d.get_temp(notice_id))
        });
        if let Some((text, _)) = cached {
            let max_txt_w = (auto_w - 18.0).max(80.0);
            let tr_text = crate::i18n::tr_dyn(&text);
            let mut label = crate::util::clamp_text(tr_text.as_ref(), 34);
            let txt_col = theme::text_dim().linear_multiply(ease);
            let mut galley = ui.painter().layout_no_wrap(
                label.clone(),
                egui::FontId::proportional(10.5),
                txt_col,
            );
            while galley.size().x > max_txt_w && label.chars().count() > 6 {
                let n = label.chars().count().saturating_sub(2);
                let cut: String = label.chars().take(n).collect();
                label = format!("{cut}…");
                galley = ui.painter().layout_no_wrap(
                    label.clone(),
                    egui::FontId::proportional(10.5),
                    txt_col,
                );
            }
            let drawer_w = auto_w;
            let drawer_h = 20.0;
            let closed_y = auto_rect.bottom() - drawer_h;
            let open_y = auto_rect.bottom() + 9.0;
            let top_y = closed_y + (open_y - closed_y) * ease;
            let drawer_rect = egui::Rect::from_min_size(
                egui::pos2(auto_rect.left(), top_y),
                egui::vec2(drawer_w, drawer_h),
            );
            let clip = egui::Rect::from_min_max(
                egui::pos2(drawer_rect.left() - 2.0, auto_rect.center().y),
                egui::pos2(drawer_rect.right() + 2.0, open_y + drawer_h + 4.0),
            );
            let dp = ui.painter().with_clip_rect(clip);
            let dark_bg = if theme::is_light() {
                theme::bg_raised()
            } else {
                egui::Color32::from_rgb(0x09, 0x0A, 0x0D)
            };
            dp.rect_filled(
                drawer_rect,
                egui::CornerRadius::same(10),
                dark_bg.linear_multiply(ease),
            );
            dp.galley(
                egui::pos2(
                    drawer_rect.center().x - galley.size().x * 0.5,
                    drawer_rect.center().y - galley.size().y * 0.5,
                ),
                galley,
                txt_col,
            );
        }
    }

    // Кнопка Auto (рисуем поверх выдвижной плашки).
    let auto_resp = ui.interact(
        auto_rect,
        ui.id().with("auto_toggle"),
        egui::Sense::click(),
    );
    let spin_override = ctx
        .inputs
        .auto_spin_until
        .is_some_and(|t| t > std::time::Instant::now());
    let subs_starting = matches!(s.vpn.state, SubState::Starting)
        || matches!(s.dpi.state, SubState::Starting)
        || matches!(s.tg.state, SubState::Starting)
        || (s.want_vpn && s.vpn.state != SubState::Running && s.vpn.state != SubState::Error)
        || (s.want_dpi && s.dpi.state != SubState::Running && s.dpi.state != SubState::Error)
        || (s.want_tg && s.tg.state != SubState::Running && s.tg.state != SubState::Error);
    let auto_busy = auto
        && (s.bench.running
            || s.auto_action.is_some()
            || spin_override
            || subs_starting);
    draw_auto_button(
        ui,
        auto_rect,
        auto && !subs_starting,
        auto_busy,
        auto_resp.hovered(),
        auto_resp.is_pointer_button_down_on(),
    );
    if auto_resp.clicked() {
        let next = !auto;
        if next {
            ctx.inputs.auto_spin_until =
                Some(std::time::Instant::now() + std::time::Duration::from_millis(1200));
        } else {
            ctx.inputs.auto_spin_until = None;
        }
        ctx.send(Command::SetAuto(next));
    }
    auto_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
}

struct CardSpec {
    active: bool,
    want_on: bool,
    state: SubState,
    switching: bool,
    /// Работает, но что-то не так (чужой VPN, мёртвый узел) - жёлтая рамка.
    warn: bool,
    icon: Icon,
    title: &'static str,
    detail: String,
}

fn draw_card(ui: &mut egui::Ui, rect: egui::Rect, spec: &CardSpec, _auto: bool) -> egui::Response {
    let color = state_color(spec.state);
    let loading = matches!(spec.state, SubState::Starting | SubState::Stopping);
    let error = matches!(spec.state, SubState::Error);
    let missing = matches!(spec.state, SubState::NotInstalled);
    let badge_icon = match spec.state {
        SubState::Running => Some(Icon::Check),
        SubState::Error | SubState::NotInstalled => Some(Icon::Close),
        SubState::Paused => Some(Icon::Timer),
        _ => None,
    };
    let raw_detail = spec.detail.replace(" (агрессия)", "");
    let sub_line = if !spec.want_on && !loading {
        if raw_detail == "Добавьте VPN" {
            raw_detail
        } else {
            "выключено".to_string()
        }
    } else if raw_detail.is_empty()
        || raw_detail.eq_ignore_ascii_case("выключено")
        || raw_detail.eq_ignore_ascii_case("выключить")
        || raw_detail.eq_ignore_ascii_case("включить")
    {
        "запуск…".to_string()
    } else {
        raw_detail
    };
    let sub_tr = crate::i18n::tr_dyn(&sub_line);
    let ov_spec = OverviewCardSpec {
        id_salt: "home",
        active: spec.active,
        busy: loading || spec.switching,
        error,
        // Жёлтая подложка, пока что-то делается (запуск/пересадка узла).
        warn: missing || spec.warn,
        state_color: if spec.switching || loading { theme::warn() } else { color },
        badge_icon,
        icon: spec.icon,
        title: spec.title,
        detail: sub_tr.as_ref(),
        detail_active: spec.active,
    };
    draw_overview_card(ui, rect, &ov_spec)
}

fn draw_auto_button(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    on: bool,
    busy: bool,
    hovered: bool,
    pressed: bool,
) {
    let painter = ui.painter().with_clip_rect(rect.expand(2.0));
    let anim = ui
        .ctx()
        .animate_bool_with_time(ui.id().with("auto_btn_anim"), on, 0.24);
    let busy_t = ui
        .ctx()
        .animate_bool_with_time(ui.id().with("auto_btn_busy"), busy, 0.24);
    let hov_t = ui
        .ctx()
        .animate_bool_with_time(ui.id().with("auto_btn_hov"), hovered, 0.16);
    let radius_f = rect.height() * 0.5;
    let radius = egui::CornerRadius::same(radius_f.floor() as u8);

    let off_rest = if theme::is_light() { theme::card() } else { egui::Color32::from_rgb(0x11, 0x13, 0x18) };
    let off_hov = if theme::is_light() { theme::overlay(6) } else { egui::Color32::from_rgb(0x18, 0x1C, 0x24) };
    let off_col = if pressed {
        theme::mix(off_rest, egui::Color32::BLACK, 0.15)
    } else {
        theme::mix(off_rest, off_hov, hov_t)
    };
    let on_rest = if theme::is_light() {
        theme::mix(theme::card(), theme::ok(), 0.16)
    } else {
        egui::Color32::from_rgb(0x14, 0x2E, 0x21)
    };
    let on_hov = if theme::is_light() {
        theme::mix(theme::card(), theme::ok(), 0.22)
    } else {
        egui::Color32::from_rgb(0x19, 0x38, 0x29)
    };
    let on_col = if pressed {
        theme::mix(on_rest, egui::Color32::BLACK, 0.12)
    } else {
        theme::mix(on_rest, on_hov, hov_t)
    };
    let fill_col = theme::mix(off_col, on_col, anim);
    painter.rect_filled(rect, radius, fill_col);

    let on_fg = if theme::is_light() {
        theme::ok()
    } else {
        egui::Color32::from_rgb(0x9C, 0xEE, 0xB8)
    };
    let fg = theme::mix(theme::text(), on_fg, anim);
    let label = crate::i18n::tr("Автоматически");
    let galley = painter.layout_no_wrap(label.to_owned(), theme::medium(12.5), fg);
    // Иконка слева и текст ровно по центру кнопки.
    let icon = (rect.height() - 26.5).clamp(13.0, 14.0);
    let inset = (rect.height() - icon) * 0.5;
    let icon_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + inset, rect.top() + inset),
        egui::vec2(icon, icon),
    );
    if busy_t > 0.01 {
        let ease = busy_t * busy_t * (3.0 - 2.0 * busy_t);
        crate::ui::widgets::draw_spinner(
            &painter,
            icon_rect,
            fg.linear_multiply(ease),
            ui.input(|i| i.time) as f32,
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }
    if 1.0 - busy_t > 0.01 {
        let idle_icon = if on { Icon::Check } else { Icon::Bolt };
        draw_icon(
            &painter,
            icon_rect,
            idle_icon,
            fg.linear_multiply(1.0 - busy_t),
        );
    }
    painter.galley(
        egui::pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        fg,
    );
}

/// «Починить интернет» - компактная пилюля у нижней кромки.
pub(crate) fn repair_footer(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let width = ui.available_width();
    let (area, _) = ui.allocate_exact_size(egui::vec2(width, REPAIR_H), egui::Sense::hover());
    let rect = egui::Rect::from_center_size(
        area.center(),
        egui::vec2(236.0_f32.min(width), REPAIR_H),
    );
    let resp = ui.interact(
        rect,
        ui.id().with("repair_internet"),
        egui::Sense::click(),
    );
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let busy_t = ui
        .ctx()
        .animate_bool_with_time(ui.id().with("repair_btn_busy"), s.repairing, 0.24);
    let hov_t = ui
        .ctx()
        .animate_bool_with_time(ui.id().with("repair_btn_hov"), hovered, 0.16);
    let real_offline = !s.online && s.cause.is_some();
    let base_col = if real_offline { theme::warn() } else { theme::text() };
    let color = theme::mix(base_col, theme::accent(), busy_t);
    let painter = ui.painter().with_clip_rect(rect.expand(2.0));
    let radius = egui::CornerRadius::same((rect.height() * 0.5).floor() as u8);
    let rest_fill = if theme::is_light() {
        theme::overlay(2)
    } else {
        egui::Color32::from_rgb(0x0E, 0x10, 0x15)
    };
    let active_fill = if theme::is_light() {
        theme::overlay(5)
    } else {
        egui::Color32::from_rgb(0x16, 0x18, 0x1F)
    };
    let fill = if pressed {
        if theme::is_light() { theme::overlay(8) } else { egui::Color32::from_rgb(0x0B, 0x0C, 0x10) }
    } else {
        theme::mix(rest_fill, active_fill, hov_t.max(busy_t))
    };
    painter.rect_filled(rect, radius, fill);
    let icon = (rect.height() - 26.5).clamp(13.0, 14.0);
    let inset = (rect.height() - icon) * 0.5;
    let icon_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + inset, rect.top() + inset),
        egui::vec2(icon, icon),
    );
    if busy_t > 0.01 {
        let ease = busy_t * busy_t * (3.0 - 2.0 * busy_t);
        crate::ui::widgets::draw_spinner(
            &painter,
            icon_rect,
            color.linear_multiply(ease),
            ui.input(|i| i.time) as f32,
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }
    if 1.0 - busy_t > 0.01 {
        draw_icon(
            &painter,
            icon_rect,
            Icon::Healing,
            color.linear_multiply(1.0 - busy_t),
        );
    }
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        if s.repairing {
            crate::i18n::tr("Чиню интернет…")
        } else {
            crate::i18n::tr("Починить интернет")
        },
        theme::medium(12.5),
        color,
    );
    if resp.clicked() && !s.repairing {
        ctx.send(Command::RepairInternet);
        ctx.toast("Анализирую сеть, сбрасываю DNS и чиню подключение…");
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
}

// ─────────────────────────────────────── баннеры

/// Баннер «нет прав администратора» - с кнопкой перезапуска через UAC.
fn admin_banner(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    // Без обводки: блок отделяет только тёплая подложка.
    card_tinted(ui, theme::warn(), 0.06, |ui| {
        ui.horizontal(|ui| {
            icon_badge_filled(ui, theme::warn(), 36.0);
            ui.add_space(12.0);
            let actions = 210.0;
            let text_w = (ui.available_width() - actions - 8.0).max(120.0);
            ui.allocate_ui_with_layout(
                egui::vec2(text_w, 38.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        egui::RichText::new(crate::i18n::tr("Ограниченный режим"))
                            .font(theme::medium(13.5))
                            .color(theme::warn()),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "Разрешите один раз - и приложение всегда запускается с правами администратора.",
                            )
                            .size(11.5)
                            .color(theme::text_dim()),
                        )
                        .truncate(),
                    );
                },
            );
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 34.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if action_button(ui, "Перезапустить с правами", theme::warn(), false) {
                        // Один UAC - и права запоминаются: при следующем
                        // запуске сработает задача Планировщика без запроса.
                        ctx.cfg.ui.always_admin = true;
                        ctx.save();
                        match crate::platform::elevate::restart() {
                            Ok(()) => {
                                ctx.toast("Подтвердите запрос UAC - права запомнятся");
                                std::thread::sleep(std::time::Duration::from_millis(250));
                                crate::platform::sysproxy::clear();
                                crate::platform::sysproxy::clear_split_dns();
                                std::process::exit(0);
                            }
                            Err(err) => {
                                ctx.toast(format!("Не удалось запросить права: {err}"));
                            }
                        }
                    }
                },
            );
        });
    });
}

fn install_card(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let Some(install) = &ctx.snap.install else {
        return;
    };
    let color = if install.error.is_some() {
        theme::danger()
    } else {
        theme::accent()
    };
    card(ui, |ui| {
        ui.horizontal(|ui| {
            crate::ui::widgets::spinner(ui, 18.0, color);
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(crate::i18n::tr_dyn(&format!("Установка · {}", install.component)).into_owned())
                    .font(theme::medium(13.0))
                    .color(theme::text()),
            );
            ui.add(
                egui::ProgressBar::new(install.percent)
                    .fill(color)
                    .desired_width(140.0)
                    .desired_height(3.0),
            );
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 18.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.label(
                        egui::RichText::new(&install.message)
                            .size(11.0)
                            .color(theme::text_faint()),
                    );
                },
            );
        });
        if let Some(err) = &install.error {
            ui.label(egui::RichText::new(err).size(11.0).color(theme::danger()));
        }
    });
}
