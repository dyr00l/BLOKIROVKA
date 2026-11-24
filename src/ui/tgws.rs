//! TgWsProxy: локальный MTProto-прокси через WebSocket + Cloudflare.

use eframe::egui;

use super::widgets::*;
use super::UiCtx;
use crate::components::download::Component;
use crate::core::runtime::Command;
use crate::theme;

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
    if s.tg.state == crate::core::runtime::SubState::NotInstalled {
        egui::Frame::new()
            .fill(theme::tint(theme::warn(), 24))
            .stroke(egui::Stroke::new(1.0_f32, theme::tint(theme::warn(), 85)))
            .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("TgWsProxy не установлен.")
                            .size(12.0)
                            .color(theme::warn()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if action_button(ui, "Установить", theme::warn(), true) {
                            ctx.send(Command::Install(Component::TgWs));
                        }
                    });
                });
            });
        ui.add_space(10.0);
    } else if s.tg.state == crate::core::runtime::SubState::Error {
        egui::Frame::new()
            .fill(theme::tint(theme::danger(), 24))
            .stroke(egui::Stroke::new(1.0_f32, theme::tint(theme::danger(), 85)))
            .corner_radius(egui::CornerRadius::same(theme::RADIUS_CARD))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(&s.tg.detail)
                        .size(12.0)
                        .color(theme::danger()),
                );
            });
        ui.add_space(10.0);
    }

    let mut dirty = false;
    {
        let cfg = &mut *ctx.cfg;

    card(ui, |ui| {
        section(ui, "Подключение", Some("один экземпляр, без отдельного окна"));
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
            dirty |= resp.lost_focus();
            ui.add_space(10.0);
            ui.label(
                egui::RichText::new("Порт")
                    .size(12.5)
                    .color(theme::text_dim()),
            );
            dirty |= ui
                .add(egui::DragValue::new(&mut cfg.tg.port).range(1..=65535))
                .changed();
        });
        ui.add_space(4.0);
        dirty |= check(ui, &mut cfg.tg.use_cfproxy, "Через Cloudflare-прокси (рекомендуется)").changed();
        dirty |= check(ui, &mut cfg.tg.use_h2, "HTTP/2 для WebSocket").changed();
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("Свой домен Cloudflare Worker (необязательно)")
                .size(12.0)
                .color(theme::text_dim()),
        );
        let resp = ui.add(
            egui::TextEdit::singleline(
                cfg.tg.worker_domain.get_or_insert_with(String::new),
            )
            .hint_text("worker.example.workers.dev")
            .desired_width(f32::INFINITY),
        );
        if resp.lost_focus() {
            dirty = true;
            if cfg.tg.worker_domain.as_deref() == Some("") {
                cfg.tg.worker_domain = None;
            }
        }
        small(
            ui,
            "Свой Worker повышает стабильность, если общий Cloudflare-пул перегружен.",
        );
    });
    ui.add_space(10.0);

    card(ui, |ui| {
        section(ui, "Производительность", Some("для слабых сетей и мобильного интернета"));
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Буфер, КБ")
                    .size(12.5)
                    .color(theme::text_dim()),
            );
            dirty |= ui
                .add(egui::DragValue::new(&mut cfg.tg.buffer_kb).range(32..=2048))
                .changed();
            ui.add_space(14.0);
            ui.label(
                egui::RichText::new("Пул соединений")
                    .size(12.5)
                    .color(theme::text_dim()),
            );
            dirty |= ui
                .add(egui::DragValue::new(&mut cfg.tg.pool_size).range(1..=16))
                .changed();
        });
        small(ui, "Больше пул — быстрее переключение между чатами, но выше расход памяти.");
        divider(ui);
        dirty |= check(
            ui,
            &mut cfg.tg.force_test_dc,
            "Тестовые DC Telegram (если обычные недоступны)",
        )
        .changed();
        dirty |= check(
            ui,
            &mut cfg.tg.no_secure,
            "Без TLS — только для отладки, небезопасно",
        )
        .changed();
    });
    ui.add_space(10.0);
    }

    card(ui, |ui| {
        section(ui, "Подключение в Telegram", Some("секрет показывается замаскированным"));
        let link = ctx.cfg.tg.link();
        let masked = link.replace(&ctx.cfg.tg.secret, &crate::util::mask_secret(&ctx.cfg.tg.secret));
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

    if dirty {
        ctx.save();
        ctx.toast("TgWsProxy: настройки сохранены");
    }
}
