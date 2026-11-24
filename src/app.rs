use std::time::{Duration, Instant};

use eframe::egui;

use crate::core::config::{AppConfig, Paths};
use crate::core::runtime::{Command, Handle, Snapshot};
use crate::platform::tray::{TrayAction, TrayState};
use crate::ui::{Inputs, Screen, UiCtx};

pub struct App {
    handle: Handle,
    cfg: AppConfig,
    paths: Paths,
    allow_close: bool,
    screen: Screen,
    inputs: Inputs,
    toast: Option<(String, Instant)>,
    maximized: bool,
    hide_frames: u8,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        paths: Paths,
        cfg: AppConfig,
        start_hidden: bool,
    ) -> Self {
        crate::theme::install(&cc.egui_ctx);
        let handle = crate::core::runtime::spawn(cc.egui_ctx.clone(), paths.clone(), cfg.clone());
        let snapshot = handle.snapshot();
        spawn_tray(handle.clone(), tray_state(&snapshot));
        Self {
            handle,
            cfg,
            paths,
            allow_close: false,
            screen: Screen::Home,
            inputs: Inputs::new(),
            toast: None,
            maximized: false,
            hide_frames: if start_hidden { 2 } else { 0 },
        }
    }

    fn titlebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let snap = self.handle.snapshot();
        let full = ui.max_rect();
        let controls = 132.0;
        let drag_rect = egui::Rect::from_min_max(
            full.min,
            egui::pos2(full.max.x - controls, full.max.y),
        );
        let response = ui.interact(
            drag_rect,
            ui.id().with("title_drag"),
            egui::Sense::click_and_drag(),
        );
        if response.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if response.double_clicked() {
            self.maximized = !self.maximized;
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(self.maximized));
        }

        let painter = ui.painter();
        let logo_rect = egui::Rect::from_min_size(
            egui::pos2(full.left() + 14.0, full.center().y - 9.0),
            egui::vec2(18.0, 18.0),
        );
        crate::ui::widgets::draw_icon(
            painter,
            logo_rect,
            crate::ui::widgets::Icon::Shield,
            crate::theme::VPN,
        );
        painter.text(
            egui::pos2(full.left() + 40.0, full.center().y),
            egui::Align2::LEFT_CENTER,
            "BLOKIROVKA",
            crate::theme::semibold(13.0),
            crate::theme::TEXT,
        );

        let status = if !snap.admin {
            ("нужны права администратора", crate::theme::WARN)
        } else if snap.auto {
            ("Auto · защита включена", crate::theme::AUTO)
        } else {
            ("ручной режим", crate::theme::TEXT_FAINT)
        };
        let status_x = full.left() + 150.0;
        painter.circle_filled(
            egui::pos2(status_x, full.center().y),
            3.5,
            status.1.gamma_multiply(0.9),
        );
        painter.text(
            egui::pos2(status_x + 10.0, full.center().y),
            egui::Align2::LEFT_CENTER,
            status.0,
            egui::FontId::proportional(11.5),
            crate::theme::TEXT_FAINT,
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if window_button(ui, "✕", crate::theme::DANGER) {
                if self.cfg.ui.close_to_tray {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                } else {
                    self.allow_close = true;
                    self.handle.send(Command::Shutdown);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            if window_button(ui, "□", crate::theme::TEXT_DIM) {
                self.maximized = !self.maximized;
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(self.maximized));
            }
            if window_button(ui, "—", crate::theme::TEXT_DIM) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let snap = self.handle.snapshot();
        ui.add_space(4.0);
        for screen in Screen::ALL {
            if crate::ui::widgets::nav_item(ui, self.screen == screen, screen.title()) {
                self.screen = screen;
            }
            ui.add_space(3.0);
        }

        ui.add_space(10.0);
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!("BLOKIROVKA {}", env!("CARGO_PKG_VERSION")))
                    .size(10.0)
                    .color(crate::theme::TEXT_FAINT),
            );
            ui.label(
                egui::RichText::new(format!("сеть {}", snap.network))
                    .size(10.5)
                    .color(crate::theme::TEXT_FAINT),
            );
            if !snap.admin {
                ui.label(
                    egui::RichText::new("нет прав администратора")
                        .size(10.5)
                        .color(crate::theme::WARN),
                );
            }
            ui.add_space(8.0);

            let auto_color = if snap.auto {
                crate::theme::AUTO
            } else {
                crate::theme::TEXT_DIM
            };
            let bg = auto_color.gamma_multiply(if snap.auto { 0.16 } else { 0.06 });
            let button = egui::Button::new(
                egui::RichText::new(if snap.auto { "●  Auto включено" } else { "○  Auto выключено" })
                    .size(13.0)
                    .color(auto_color),
            )
            .fill(bg)
            .stroke(egui::Stroke::new(1.0_f32, auto_color.gamma_multiply(0.4)))
            .min_size(egui::vec2(ui.available_width(), 36.0));
            if ui.add(button).clicked() {
                self.handle.send(Command::SetAuto(!snap.auto));
            }
            ui.add_space(8.0);

            if let Some(install) = &snap.install {
                if install.active {
                    ui.add(
                        egui::ProgressBar::new(install.percent)
                            .fill(crate::theme::VPN)
                            .desired_height(5.0),
                    );
                    ui.label(
                        egui::RichText::new(&install.message)
                            .size(10.0)
                            .color(crate::theme::TEXT_FAINT),
                    );
                }
            }
        });
    }

    fn content(&mut self, ui: &mut egui::Ui) {
        let snapshot = self.handle.snapshot();
        let screen = self.screen;
        let mut ctx = UiCtx {
            snap: &snapshot,
            cfg: &mut self.cfg,
            handle: &self.handle,
            inputs: &mut self.inputs,
            paths: &self.paths,
            nav: &mut self.screen,
            toast: &mut self.toast,
        };
        match screen {
            Screen::Home => crate::ui::home::show(ui, &mut ctx),
            Screen::Vpn => crate::ui::vpn::show(ui, &mut ctx),
            Screen::Subscriptions => crate::ui::subs::show(ui, &mut ctx),
            Screen::Services => crate::ui::services::show(ui, &mut ctx),
            Screen::Settings => crate::ui::settings::show(ui, &mut ctx),
            Screen::Logs => crate::ui::logs::show(ui, &mut ctx),
        }
    }

    fn draw_toast(&mut self, ctx: &egui::Context) {
        let expired = self
            .toast
            .as_ref()
            .map(|(_, at)| at.elapsed() > Duration::from_secs(4))
            .unwrap_or(false);
        if expired {
            self.toast = None;
            return;
        }
        let Some((text, _)) = self.toast.clone() else {
            return;
        };
        egui::Area::new(egui::Id::new("toast"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-22.0, -20.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(crate::theme::CARD)
                    .stroke(egui::Stroke::new(1.0_f32, crate::theme::STROKE_STRONG))
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(text)
                                .size(12.5)
                                .color(crate::theme::TEXT),
                        );
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.hide_frames > 0 {
            // eframe показывает окно после первого кадра даже при with_visible(false),
            // поэтому скрываем его ещё раз и сразу просим следующий кадр.
            self.hide_frames -= 1;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            ctx.request_repaint();
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            if self.cfg.ui.close_to_tray {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            } else {
                self.allow_close = true;
                self.handle.send(Command::Shutdown);
            }
        }

        egui::TopBottomPanel::top("titlebar")
            .exact_height(44.0)
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::BG_RAISED)
                    .inner_margin(egui::Margin::symmetric(8, 0)),
            )
            .show(ctx, |ui| self.titlebar(ui, ctx));

        egui::SidePanel::left("nav")
            .exact_width(206.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::BG_RAISED)
                    .inner_margin(egui::Margin::symmetric(14, 14)),
            )
            .show(ctx, |ui| self.sidebar(ui));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::BG)
                    .inner_margin(egui::Margin::symmetric(22, 16)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("content")
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.content(ui));
            });

        self.draw_toast(ctx);
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

fn spawn_tray(handle: Handle, initial: TrayState) {
    let state_handle = handle.clone();
    let action_handle = handle;
    crate::platform::tray::spawn(
        initial,
        move || tray_state(&state_handle.snapshot()),
        move |action| match action {
            TrayAction::Show => {
                crate::platform::winapi::show_window_by_title("BLOKIROVKA");
            }
            TrayAction::ToggleAuto => {
                let snap = action_handle.snapshot();
                action_handle.send(Command::SetAuto(!snap.auto));
            }
            TrayAction::ToggleVpn => {
                let snap = action_handle.snapshot();
                action_handle.send(Command::SetVpn(!snap.want_vpn));
            }
            TrayAction::ToggleDpi => {
                let snap = action_handle.snapshot();
                action_handle.send(Command::SetDpi(!snap.want_dpi));
            }
            TrayAction::ToggleTg => {
                let snap = action_handle.snapshot();
                action_handle.send(Command::SetTg(!snap.want_tg));
            }
            TrayAction::Diagnostics => {
                crate::platform::winapi::show_window_by_title("BLOKIROVKA");
                action_handle.send(Command::ProbeNow);
            }
            TrayAction::Quit => {
                action_handle.send(Command::Shutdown);
                std::thread::sleep(Duration::from_millis(450));
                std::process::exit(0);
            }
        },
    );
}

fn tray_state(snap: &Snapshot) -> TrayState {
    TrayState {
        auto: snap.auto,
        vpn: snap.want_vpn,
        dpi: snap.want_dpi,
        tg: snap.want_tg,
        health: match snap.health {
            crate::core::health::HealthLevel::Down => 2,
            crate::core::health::HealthLevel::Degraded => 1,
            _ => 0,
        },
    }
}

fn window_button(ui: &mut egui::Ui, glyph: &str, color: egui::Color32) -> bool {
    let button = egui::Button::new(
        egui::RichText::new(glyph)
            .size(13.0)
            .color(color),
    )
    .frame(false)
    .min_size(egui::vec2(34.0, 28.0));
    ui.add(button)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
