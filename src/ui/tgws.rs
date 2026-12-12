//! TgWsProxy: встроенный MTProto-прокси Telegram в стиле Happ с адаптивным режимом.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::core::runtime::{Command, SubState};
use crate::theme;

struct Preset {
    name: &'static str,
    hint: &'static str,
    icon: Icon,
    buffer_kb: u32,
    pool_size: u32,
    h2: bool,
}

const PRESETS: [Preset; 3] = [
    Preset {
        name: "Экономный",
        hint: "64 КБ · 2 потока",
        icon: Icon::Shield,
        buffer_kb: 64,
        pool_size: 2,
        h2: true,
    },
    Preset {
        name: "Оптимальный",
        hint: "128 КБ · 2 потока",
        icon: Icon::Bolt,
        buffer_kb: 128,
        pool_size: 2,
        h2: true,
    },
    Preset {
        name: "Быстрый",
        hint: "256 КБ · 4 потока",
        icon: Icon::Rocket,
        buffer_kb: 256,
        pool_size: 4,
        h2: true,
    },
];

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    let subtitle = format!(
        "Восстановлено: {}    Трафик: {}",
        s.stats.tg_media_fixes,
        crate::util::format_bytes(s.stats.tg_traffic)
    );
    screen_header(ui, "", "TgWsProxy", &subtitle, |_ui| {});
    ui.add_space(14.0);

    let mut tab = ctx.inputs.tg_tab.min(1);
    tabs(ui, &mut tab, &["Подключение", "Настройка"]);
    ctx.inputs.tg_tab = tab;

    ui.add_space(10.0);
    if s.tg.state == SubState::Error {
        card_tinted(ui, theme::danger(), 0.08, |ui| {
            ui.label(egui::RichText::new(&s.tg.detail).size(12.5).color(theme::danger()));
        });
        ui.add_space(10.0);
    }

    let mut dirty = false;
    let tab_snap = tab;
    tab_transition(ui, "tg_tabs", tab_snap, |ui| match tab_snap {
        1 => settings_tab(ui, ctx, &mut dirty),
        _ => connect_tab(ui, ctx, &mut dirty),
    });

    if dirty {
        ctx.save();
        ctx.toast("TgWsProxy: настройки сохранены");
    }
}

fn connect_tab(ui: &mut egui::Ui, ctx: &mut UiCtx, dirty: &mut bool) {
    let s = ctx.snap;
    let link = ctx.cfg.tg.link();
    let running = s.tg.state == SubState::Running;
    let busy = matches!(s.tg.state, SubState::Starting | SubState::Stopping);
    let orb_color = if running {
        theme::ok()
    } else if busy {
        theme::warn()
    } else if s.tg.state == SubState::Error {
        theme::danger()
    } else {
        theme::text_faint()
    };

    let mut add_tg_clicked = false;
    let mut copy_clicked = false;
    let mut add_btn_rect: Option<egui::Rect> = None;

    // Главная карточка «Подключено» с фирменным градиентом как на «Обзоре».
    card_hero(ui, orb_color, running || busy, |ui| {
        ui.horizontal(|ui| {
            if power_orb(
                ui,
                "tg_power_orb",
                running,
                busy,
                orb_color,
                if s.want_tg {
                    "Отключить TgWsProxy"
                } else {
                    "Включить TgWsProxy"
                },
            ) {
                ctx.send(Command::SetTg(!s.want_tg));
            }

            ui.add_space(14.0);

            let cfg = &mut *ctx.cfg;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let title = if running {
                    "Подключено"
                } else if s.tg.state == SubState::Starting {
                    "Запускаю…"
                } else if s.tg.state == SubState::Stopping {
                    "Останавливаю…"
                } else if s.tg.state == SubState::Paused {
                    "На паузе"
                } else if s.tg.state == SubState::Error {
                    "Ошибка запуска"
                } else {
                    "Отключено"
                };

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(crate::i18n::tr(title))
                            .font(theme::semibold(20.0))
                            .color(theme::text()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if round_icon_button_dark(
                            ui,
                            Icon::Copy,
                            theme::control_height(),
                            "Скопировать ссылку",
                        ) {
                            copy_clicked = true;
                        }
                        let btn_resp = ui.scope(|ui| {
                            add_tg_clicked = dark_action_button(ui, "Добавить в Telegram");
                        });
                        add_btn_rect = Some(btn_resp.response.rect);
                    });
                });

                // Активный режим работы под статусом «Подключено»: только
                // когда прокси живой, с плавным появлением.
                ui.add_space(-2.0);
                let meta_a = ui
                    .ctx()
                    .animate_bool_with_time(ui.id().with("tg_hero_mode"), running, 0.30);
                if meta_a > 0.01 {
                    let mode_label = cfg.tg.mode_name();
                    ui.horizontal(|ui| {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(egui::vec2(15.0, 15.0), egui::Sense::hover());
                        draw_icon(ui.painter(), icon_rect, Icon::Bolt, orb_color);
                        ui.label(
                            egui::RichText::new(crate::i18n::tr_dyn(mode_label).as_ref())
                                .font(theme::medium(13.5))
                                .color(theme::text_dim().linear_multiply(meta_a)),
                        );
                        if s.tg.detail.contains("VPN") {
                            pill(ui, "Медиа через VPN", theme::text_faint());
                        }
                    });
                }
            });
        });
    });

    if copy_clicked {
        ui.ctx().copy_text(link.clone());
        ctx.toast("Ссылка прокси скопирована");
    }

    if add_tg_clicked {
        ctx.inputs.tg_clients = crate::platform::winapi::detect_telegram_clients();
        ctx.inputs.tg_picker_open = !ctx.inputs.tg_picker_open;
    }

    // Компактное всплывающее меню установленных клиентов прямо НАД кнопкой «Добавить в Telegram».
    let popup_t = ui.ctx().animate_bool_with_time(
        ui.id().with("tg_picker_anim"),
        ctx.inputs.tg_picker_open,
        0.16,
    );
    if popup_t > 0.01 {
        let ease = popup_t * popup_t * (3.0 - 2.0 * popup_t);
        if let Some(anchor) = add_btn_rect {
            let area_resp = egui::Area::new(ui.id().with("tg_clients_popup"))
                .order(egui::Order::Foreground)
                .pivot(egui::Align2::RIGHT_BOTTOM)
                .fixed_pos(egui::pos2(anchor.right(), anchor.top() - 2.0 - 6.0 * ease))
                .show(ui.ctx(), |ui| {
                    ui.multiply_opacity(ease);
                    let frame = egui::Frame::new()
                        .fill(theme::bg_raised())
                        .stroke(egui::Stroke::new(1.0_f32, theme::stroke_strong()))
                        .corner_radius(egui::CornerRadius::same(14))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .shadow(egui::epaint::Shadow {
                            offset: [0, 6],
                            blur: 18,
                            spread: 0,
                            color: egui::Color32::from_black_alpha(110),
                        });
                    frame.show(ui, |ui| {
                        let mut chosen: Option<(String, String)> = None;
                        let mut open_default = false;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if ctx.inputs.tg_clients.is_empty() {
                                if action_button(ui, "Telegram", theme::accent(), false) {
                                    open_default = true;
                                }
                            } else {
                                for (name, path) in &ctx.inputs.tg_clients {
                                    if action_button(ui, name, theme::accent(), false) {
                                        chosen = Some((name.clone(), path.clone()));
                                    }
                                }
                            }
                        });
                        if let Some((name, path)) = chosen {
                            crate::platform::winapi::open_telegram_link_with(Some(&path), &link);
                            ctx.inputs.tg_picker_open = false;
                            ctx.toast(format!("Открываю в {name}"));
                        } else if open_default {
                            crate::platform::winapi::open_telegram_link_with(None, &link);
                            ctx.inputs.tg_picker_open = false;
                            ctx.toast("Открываю Telegram");
                        }
                    });
                });
            // Закрываем поп-ап кликом мимо него (кроме самого клика по кнопке).
            if ctx.inputs.tg_picker_open
                && !add_tg_clicked
                && ui.input(|i| i.pointer.any_pressed())
                && !area_resp.response.rect.contains(
                    ui.input(|i| i.pointer.interact_pos().unwrap_or_default()),
                )
            {
                ctx.inputs.tg_picker_open = false;
            }
        }
    }

    ui.add_space(12.0);
    // Снизу - три крупные карточки в точном стиле «Обзора» (без рамок,
    // без лишних точек/надписей «выбрать», с галочкой справа сверху).
    let width = ui.available_width();
    let gap = 14.0;
    let card_h = 104.0;
    let card_w = ((width - gap * 2.0) / 3.0).max(160.0);
    let (row_area, _) = ui.allocate_exact_size(egui::vec2(width, card_h), egui::Sense::hover());
    let cfg = &mut *ctx.cfg;
    let auto_active = cfg.tg.auto_mode;
    for (idx, preset) in PRESETS.iter().enumerate() {
        let selected = (!auto_active
            && cfg.tg.buffer_kb == preset.buffer_kb
            && cfg.tg.pool_size == preset.pool_size)
            || (auto_active && cfg.tg.mode_name() == preset.name);
        let rect = egui::Rect::from_min_size(
            egui::pos2(row_area.left() + idx as f32 * (card_w + gap), row_area.top()),
            egui::vec2(card_w, card_h),
        );
        let spec = OverviewCardSpec {
            id_salt: "tg_preset",
            active: selected,
            busy: false,
            error: false,
            warn: false,
            state_color: theme::ok(),
            badge_icon: selected.then_some(Icon::Check),
            icon: preset.icon,
            title: preset.name,
            detail: preset.hint,
            detail_active: selected,
        };
        if draw_overview_card(ui, rect, &spec).clicked() {
            cfg.tg.auto_mode = false;
            cfg.tg.buffer_kb = preset.buffer_kb;
            cfg.tg.pool_size = preset.pool_size;
            cfg.tg.use_h2 = preset.h2;
            *dirty = true;
        }
    }
}

fn settings_tab(ui: &mut egui::Ui, ctx: &mut UiCtx, dirty: &mut bool) {
    let cfg = &mut *ctx.cfg;

    card(ui, |ui| {
        section(ui, "Свой домен Cloudflare Worker", None);
        ui.add_space(4.0);
        let has_domain = cfg
            .tg
            .worker_domain
            .as_deref()
            .map(|d| !d.is_empty())
            .unwrap_or(false);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), theme::control_height()),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                if has_domain && action_button(ui, "Очистить", theme::text_dim(), false) {
                    cfg.tg.worker_domain = None;
                    *dirty = true;
                }
                let w = ui.available_width().max(120.0);
                let resp = styled_text_edit(
                    ui,
                    cfg.tg.worker_domain.get_or_insert_with(String::new),
                    "",
                    w,
                    theme::control_height(),
                );
                if resp.lost_focus() {
                    *dirty = true;
                    if cfg.tg.worker_domain.as_deref() == Some("") {
                        cfg.tg.worker_domain = None;
                    }
                }
            },
        );
    });
    ui.add_space(10.0);

    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(crate::i18n::tr("Локальный порт прокси")).size(13.0).color(theme::text()));
            ui.add_space(10.0);
            *dirty |= ui
                .add(egui::DragValue::new(&mut cfg.tg.port).range(1024..=65535))
                .changed();
        });
    });
}
