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
        // Не перекрываем края окна: там живут зоны изменения размера.
        let drag_rect = egui::Rect::from_min_max(
            egui::pos2(full.min.x + 6.0, full.min.y + 6.0),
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
            egui::pos2(full.left() + 16.0, full.center().y - 9.0),
            egui::vec2(18.0, 18.0),
        );
        crate::ui::widgets::draw_icon(
            painter,
            logo_rect,
            crate::ui::widgets::Icon::Shield,
            crate::theme::accent(),
        );
        painter.text(
            egui::pos2(full.left() + 42.0, full.center().y),
            egui::Align2::LEFT_CENTER,
            "BLOKIROVKA",
            crate::theme::semibold(13.0),
            crate::theme::TEXT,
        );

        let status = if !snap.admin {
            ("нужны права администратора", crate::theme::WARN)
        } else if snap.auto {
            ("Auto · защита включена", crate::theme::OK)
        } else {
            ("ручной режим", crate::theme::TEXT_FAINT)
        };
        let status_x = full.left() + 148.0;
        painter.circle_filled(
            egui::pos2(status_x, full.center().y),
            3.0,
            status.1.gamma_multiply(0.9),
        );
        painter.text(
            egui::pos2(status_x + 10.0, full.center().y),
            egui::Align2::LEFT_CENTER,
            status.0,
            egui::FontId::proportional(12.0),
            status.1.gamma_multiply(0.9),
        );

        // Линия-разделитель под заголовком окна (Fluent).
        painter.line_segment(
            [
                egui::pos2(full.left(), full.bottom() - 0.5),
                egui::pos2(full.right(), full.bottom() - 0.5),
            ],
            egui::Stroke::new(1.0_f32, crate::theme::STROKE),
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if window_button(ui, Caption::Close) {
                if self.cfg.ui.close_to_tray {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                } else {
                    self.allow_close = true;
                    self.handle.send(Command::Shutdown);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            if window_button(ui, Caption::Maximize) {
                self.maximized = !self.maximized;
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(self.maximized));
            }
            if window_button(ui, Caption::Minimize) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let snap = self.handle.snapshot();
        ui.add_space(2.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        for screen in Screen::ALL {
            if crate::ui::widgets::nav_item(ui, self.screen == screen, screen.title()) {
                self.screen = screen;
            }
        }

        ui.spacing_mut().item_spacing.y = 8.0;
        ui.add_space(12.0);
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(format!("BLOKIROVKA {}", env!("CARGO_PKG_VERSION")))
                    .size(10.5)
                    .color(crate::theme::TEXT_FAINT),
            );
            ui.label(
                egui::RichText::new(format!("сеть {}", snap.network))
                    .size(11.0)
                    .color(crate::theme::TEXT_FAINT),
            );
            if !snap.admin {
                ui.label(
                    egui::RichText::new("нет прав администратора")
                        .size(11.0)
                        .color(crate::theme::WARN),
                );
            }
            ui.add_space(10.0);

            let auto_color = if snap.auto {
                crate::theme::OK
            } else {
                crate::theme::TEXT_DIM
            };
            let bg = crate::theme::CARD_HOVER;
            let button = egui::Button::new(
                egui::RichText::new(if snap.auto { "Auto включено" } else { "Auto выключено" })
                    .size(13.0)
                    .color(auto_color),
            )
            .fill(bg)
            .stroke(egui::Stroke::new(1.0_f32, crate::theme::STROKE))
            .corner_radius(egui::CornerRadius::same(crate::theme::RADIUS_CONTROL))
            .min_size(egui::vec2(ui.available_width(), 34.0));
            if ui.add(button).clicked() {
                self.handle.send(Command::SetAuto(!snap.auto));
            }
            ui.add_space(10.0);

            if let Some(install) = &snap.install {
                if install.active {
                    ui.add(
                        egui::ProgressBar::new(install.percent)
                            .fill(crate::theme::accent())
                            .desired_height(4.0),
                    );
                    ui.label(
                        egui::RichText::new(crate::util::clamp_text(&install.message, 24))
                            .size(10.5)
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
                    .corner_radius(egui::CornerRadius::same(crate::theme::RADIUS_CARD))
                    .inner_margin(egui::Margin::symmetric(16, 10))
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
        // У окна без системной рамки нет своих зон изменения размера — рисуем
        // их сами по краям: 6 px, курсор и BeginResize по нажатию.
        handle_resize(ctx, self.maximized);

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
            .exact_height(crate::theme::TITLEBAR_H)
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::BG_RAISED)
                    .inner_margin(egui::Margin::symmetric(0, 0)),
            )
            .show(ctx, |ui| self.titlebar(ui, ctx));

        egui::SidePanel::left("nav")
            .exact_width(crate::theme::NAV_W)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::BG_RAISED)
                    .inner_margin(egui::Margin::symmetric(12, 12)),
            )
            .show(ctx, |ui| self.sidebar(ui));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::BG)
                    .inner_margin(egui::Margin::symmetric(24, 14)),
            )
            .show(ctx, |ui| {
                // Полоса прокрутки всегда занимает своё место: иначе её
                // появление/исчезновение меняет ширину контента, и экран
                // «дёргается» влево-вправо (жалоба про Обзор).
                egui::ScrollArea::vertical()
                    .id_salt("content")
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                    )
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.content(ui));
            });

        self.draw_toast(ctx);
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

/// Ручные зоны изменения размера для окна без системной рамки.
fn handle_resize(ctx: &egui::Context, maximized: bool) {
    if maximized {
        return;
    }
    const EDGE: f32 = 6.0;
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let rect = ctx.input(|i| i.screen_rect());
    if !rect.contains(pos) {
        return;
    }
    let left = pos.x - rect.left() <= EDGE;
    let right = rect.right() - pos.x <= EDGE;
    let top = pos.y - rect.top() <= EDGE;
    let bottom = rect.bottom() - pos.y <= EDGE;
    let (dir, cursor) = match (top, bottom, left, right) {
        (true, _, true, _) => (
            egui::ResizeDirection::NorthWest,
            egui::CursorIcon::ResizeNwSe,
        ),
        (true, _, _, true) => (
            egui::ResizeDirection::NorthEast,
            egui::CursorIcon::ResizeNeSw,
        ),
        (_, true, true, _) => (
            egui::ResizeDirection::SouthWest,
            egui::CursorIcon::ResizeNeSw,
        ),
        (_, true, _, true) => (
            egui::ResizeDirection::SouthEast,
            egui::CursorIcon::ResizeNwSe,
        ),
        (true, false, false, false) => (
            egui::ResizeDirection::North,
            egui::CursorIcon::ResizeVertical,
        ),
        (false, true, false, false) => (
            egui::ResizeDirection::South,
            egui::CursorIcon::ResizeVertical,
        ),
        (false, false, true, false) => (
            egui::ResizeDirection::West,
            egui::CursorIcon::ResizeHorizontal,
        ),
        (false, false, false, true) => (
            egui::ResizeDirection::East,
            egui::CursorIcon::ResizeHorizontal,
        ),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
    }
}

fn spawn_tray(handle: Handle, initial: TrayState) {    let state_handle = handle.clone();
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

#[derive(Clone, Copy)]
enum Caption {
    Minimize,
    Maximize,
    Close,
}

/// Кнопки заголовка Fluent: 46×32, скругление 4, красный ховер у «закрыть».
fn window_button(ui: &mut egui::Ui, kind: Caption) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(46.0, 32.0), egui::Sense::click());
    let hovered = resp.hovered();
    let is_close = matches!(kind, Caption::Close);
    if hovered {
        let bg = if is_close {
            egui::Color32::from_rgb(0xC4, 0x2B, 0x1C)
        } else {
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18)
        };
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(4), bg);
    }
    let color = if hovered && is_close {
        egui::Color32::WHITE
    } else {
        crate::theme::TEXT_DIM
    };
    let stroke = egui::Stroke::new(1.0_f32, color);
    let c = rect.center();
    let p = ui.painter();
    match kind {
        Caption::Minimize => {
            p.line_segment(
                [egui::pos2(c.x - 5.0, c.y), egui::pos2(c.x + 5.0, c.y)],
                stroke,
            );
        }
        Caption::Maximize => {
            p.rect_stroke(
                egui::Rect::from_center_size(c, egui::vec2(10.0, 10.0)),
                egui::CornerRadius::same(1),
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        Caption::Close => {
            p.line_segment(
                [
                    egui::pos2(c.x - 5.0, c.y - 5.0),
                    egui::pos2(c.x + 5.0, c.y + 5.0),
                ],
                stroke,
            );
            p.line_segment(
                [
                    egui::pos2(c.x + 5.0, c.y - 5.0),
                    egui::pos2(c.x - 5.0, c.y + 5.0),
                ],
                stroke,
            );
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
