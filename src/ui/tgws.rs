//! TgWsProxy: локальный MTProto-прокси через WebSocket + Cloudflare.
//!
//! Три вкладки: готовые профили, домены и тонкая настройка с ссылкой для Telegram.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::core::runtime::Command;
use crate::theme;

/// Готовые наборы параметров: меняют буфер, пул и HTTP/2 одной кнопкой.
struct Preset {
    id: &'static str,
    name: &'static str,
    hint: &'static str,
    icon: Icon,
    buffer_kb: u32,
    pool_size: u32,
    h2: bool,
}

const PRESETS: [Preset; 3] = [
    Preset {
        id: "stable",
        name: "Стабильный",
        hint: "Буфер 256 КБ, пул 4 — баланс для дома",
        icon: Icon::Shield,
        buffer_kb: 256,
        pool_size: 4,
        h2: true,
    },
    Preset {
        id: "fast",
        name: "Быстрый",
        hint: "Буфер 512 КБ, пул 8 — быстрее переключение чатов",
        icon: Icon::Bolt,
        buffer_kb: 512,
        pool_size: 8,
        h2: true,
    },
    Preset {
        id: "light",
        name: "Экономный",
        hint: "Буфер 128 КБ, пул 2 — для слабого интернета",
        icon: Icon::DataUsage,
        buffer_kb: 128,
        pool_size: 2,
        h2: false,
    },
];

pub fn show(ui: &mut egui::Ui, ctx: &mut UiCtx) {
    let s = ctx.snap;
    page_header(
        ui,
        "TgWsProxy",
        "Telegram через WebSocket: работает, когда прямое MTProto блокируют",
        |ui| {
            let (label, color) = if s.want_tg {
                ("Выключить", theme::danger())
            } else {
                ("Включить", theme::accent())
            };
            if action_button(ui, label, color, s.want_tg) {
                ctx.send(Command::SetTg(!s.want_tg));
            }
            ui.add_space(8.0);
            pill(ui, s.tg.state.label(), subsystem_color(&s.tg));
            status_dot(ui, subsystem_color(&s.tg));
        },
    );

    ui.add_space(10.0);
    if s.tg.state == crate::core::runtime::SubState::Error {
        banner(ui, &s.tg.detail);
    }

    let mut tab = ctx.inputs.tg_tab;
    tabs(ui, &mut tab, &["Профили", "Домены", "Настройка"]);
    ctx.inputs.tg_tab = tab;
    ui.add_space(10.0);

    let mut dirty = false;
    match tab {
        0 => profiles(ui, ctx, &mut dirty),
        1 => domains(ui, ctx, &mut dirty),
        _ => settings(ui, ctx, &mut dirty),
    }

    if dirty {
        ctx.save();
        ctx.toast("TgWsProxy: настройки сохранены");
    }
}

fn profiles(ui: &mut egui::Ui, ctx: &mut UiCtx, dirty: &mut bool) {
    let cfg = &mut *ctx.cfg;

    card(ui, |ui| {
        section(
            ui,
            "Профиль подключения",
            Some("готовые наборы буфера и пула соединений"),
        );
        let spacing = ui.spacing().item_spacing.x;
        let width = ((ui.available_width() - spacing * 2.0) / 3.0).max(150.0);
        ui.horizontal(|ui| {
            for preset in &PRESETS {
                let active = cfg.tg.buffer_kb == preset.buffer_kb
                    && cfg.tg.pool_size == preset.pool_size
                    && cfg.tg.use_h2 == preset.h2
                    && cfg.tg.use_cfproxy;
                let data = CardData {
                    active,
                    accent: theme::accent(),
                    icon: preset.icon,
                    title: preset.name,
                    state: if active { "выбран" } else { "не выбран" },
                    detail: preset.hint,
                    state_color: if active { theme::accent() } else { theme::text_faint() },
                };
                if action_card(ui, width, &data).clicked() && !active {
                    cfg.tg.buffer_kb = preset.buffer_kb;
                    cfg.tg.pool_size = preset.pool_size;
                    cfg.tg.use_h2 = preset.h2;
                    cfg.tg.use_cfproxy = true;
                    *dirty = true;
                }
            }
        });
        ui.add_space(8.0);
        *dirty |= switch(
            ui,
            &mut cfg.tg.use_cfproxy,
            "Через Cloudflare-прокси (рекомендуется)",
        )
        .changed();
        small(
            ui,
            "Без Cloudflare прокси идёт напрямую: помогает только там, где режут сам MTProto.",
        );
    });
}

fn domains(ui: &mut egui::Ui, ctx: &mut UiCtx, dirty: &mut bool) {
    let cfg = &mut *ctx.cfg;

    card(ui, |ui| {
        section(
            ui,
            "Свой домен Cloudflare Worker",
            Some("необязательно: повышает стабильность, если общий пул перегружен"),
        );
        let resp = ui.add(
            egui::TextEdit::singleline(cfg.tg.worker_domain.get_or_insert_with(String::new))
                .hint_text("worker.example.workers.dev")
                .desired_width(f32::INFINITY),
        );
        if resp.lost_focus() {
            *dirty = true;
            if cfg.tg.worker_domain.as_deref() == Some("") {
                cfg.tg.worker_domain = None;
            }
        }
        let has_domain = cfg
            .tg
            .worker_domain
            .as_deref()
            .map(|d| !d.is_empty())
            .unwrap_or(false);
        if has_domain {
            ui.add_space(6.0);
            if action_button(ui, "Убрать домен", theme::text_dim(), false) {
                cfg.tg.worker_domain = None;
                *dirty = true;
            }
        }
    });
    ui.add_space(10.0);

    card(ui, |ui| {
        section(ui, "Что используется", None);
        if cfg.tg.worker_domain.is_some() {
            kv(ui, "Канал", "свой Worker", theme::text());
        } else {
            kv(ui, "Канал", "общий пул Cloudflare", theme::text());
        }
        kv(
            ui,
            "Транспорт",
            if cfg.tg.use_h2 {
                "WebSocket поверх HTTP/2"
            } else {
                "WebSocket"
            },
            theme::text(),
        );
        small(
            ui,
            "Домены Telegram прокси не подменяет: он принимает MTProto на 127.0.0.1 и упаковывает его в WebSocket.",
        );
    });
}

fn settings(ui: &mut egui::Ui, ctx: &mut UiCtx, dirty: &mut bool) {
    let link = ctx.cfg.tg.link();
    let masked = link.replace(
        &ctx.cfg.tg.secret,
        &crate::util::mask_secret(&ctx.cfg.tg.secret),
    );

    {
        let cfg = &mut *ctx.cfg;
        card(ui, |ui| {
            section(ui, "Подключение", Some("встроенный прокси, отдельного процесса нет"));
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Хост")
                        .size(12.5)
                        .color(theme::text_dim()),
                );
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut cfg.tg.host)
                        .hint_text("127.0.0.1")
                        .desired_width(130.0),
                );
                *dirty |= resp.lost_focus();
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new("Порт")
                        .size(12.5)
                        .color(theme::text_dim()),
                );
                *dirty |= ui
                    .add(egui::DragValue::new(&mut cfg.tg.port).range(1..=65535))
                    .changed();
            });
            ui.add_space(6.0);
            *dirty |= check(ui, &mut cfg.tg.use_h2, "HTTP/2 для WebSocket").changed();
            *dirty |= check(
                ui,
                &mut cfg.tg.force_test_dc,
                "Тестовые DC Telegram (если обычные недоступны)",
            )
            .changed();
            *dirty |= check(
                ui,
                &mut cfg.tg.no_secure,
                "Без TLS — только для отладки, небезопасно",
            )
            .changed();
        });
        ui.add_space(10.0);

        card(ui, |ui| {
            section(
                ui,
                "Производительность",
                Some("для слабых сетей и мобильного интернета"),
            );
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Буфер, КБ")
                        .size(12.5)
                        .color(theme::text_dim()),
                );
                *dirty |= ui
                    .add(egui::DragValue::new(&mut cfg.tg.buffer_kb).range(32..=2048))
                    .changed();
                ui.add_space(14.0);
                ui.label(
                    egui::RichText::new("Пул соединений")
                        .size(12.5)
                        .color(theme::text_dim()),
                );
                *dirty |= ui
                    .add(egui::DragValue::new(&mut cfg.tg.pool_size).range(1..=16))
                    .changed();
            });
            small(
                ui,
                "Больше пул — быстрее переключение между чатами, но выше расход памяти.",
            );
        });
    }
    ui.add_space(10.0);

    card(ui, |ui| {
        section(ui, "Подключение в Telegram", Some("секрет показывается замаскированным"));
        ui.label(
            egui::RichText::new(crate::util::clamp_text(&masked, 64))
                .size(11.0)
                .color(theme::text_faint()),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if action_button(ui, "Открыть в Telegram", theme::accent(), true) {
                match open::that(&link) {
                    Ok(()) => ctx.toast("Telegram предложит включить прокси"),
                    Err(err) => ctx.toast(format!("Не удалось открыть Telegram: {err}")),
                }
            }
            if action_button(ui, "Скопировать ссылку", theme::text_dim(), false) {
                ui.ctx().copy_text(link.clone());
                ctx.toast("Ссылка скопирована");
            }
        });
        small(
            ui,
            "Или вручную: Telegram → Настройки → Продвинутые → Прокси → Добавить прокси.",
        );
    });
}

fn banner(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(theme::tint(theme::danger(), 24))
        .stroke(egui::Stroke::new(1.0_f32, theme::tint(theme::danger(), 85)))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(12.0).color(theme::danger()));
        });
    ui.add_space(10.0);
}
