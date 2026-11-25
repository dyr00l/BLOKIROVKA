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
    nav_collapsed: bool,
    hide_frames: u8,
    history: Vec<Screen>,
    history_pos: usize,
    size_dirty: Option<Instant>,
    last_size: Option<egui::Vec2>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        paths: Paths,
        cfg: AppConfig,
        start_hidden: bool,
        start_page: Option<(Screen, Option<usize>)>,
    ) -> Self {
        crate::theme::install(&cc.egui_ctx);
        let maximized = cfg.ui.window_maximized;
        let nav_collapsed = cfg.ui.nav_collapsed;
        let handle = crate::core::runtime::spawn(cc.egui_ctx.clone(), paths.clone(), cfg.clone());
        let snapshot = handle.snapshot();
        spawn_tray(handle.clone(), tray_state(&snapshot));
        let (screen, tab) = match start_page {
            Some((screen, tab)) => (screen, tab),
            None => (Screen::Home, None),
        };
        let mut inputs = Inputs::new();
        if let Some(tab) = tab {
            match screen {
                Screen::Vpn => inputs.vpn_tab = tab,
                Screen::Zapret => inputs.zapret_tab = tab,
                Screen::Tgws => inputs.tg_tab = tab,
                Screen::Settings => inputs.settings_tab = tab,
                _ => {}
            }
        }
        Self {
            handle,
            cfg,
            paths,
            allow_close: false,
            screen,
            inputs,
            toast: None,
            maximized,
            nav_collapsed,
            hide_frames: if start_hidden { 2 } else { 0 },
            history: vec![screen],
            history_pos: 0,
            size_dirty: None,
            last_size: None,
        }
    }

    fn titlebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let snap = self.handle.snapshot();
        let full = ui.max_rect();
        let controls = 138.0;
        // Тянем окно за всю свободную часть панели, включая логотип и статус.
        let drag_rect = egui::Rect::from_min_max(
            egui::pos2(full.min.x + 4.0, full.min.y + 4.0),
            egui::pos2(full.max.x - controls, full.max.y - 2.0),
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
            egui::pos2(full.left() + 15.0, full.center().y - 9.0),
            egui::vec2(18.0, 18.0),
        );
        crate::ui::widgets::draw_icon(
            painter,
            logo_rect,
            crate::ui::widgets::Icon::Shield,
            crate::theme::accent(),
        );
        painter.text(
            egui::pos2(full.left() + 40.0, full.center().y),
            egui::Align2::LEFT_CENTER,
            "BLOKIROVKA",
            crate::theme::semibold(12.5),
            crate::theme::text(),
        );

        let status = if !snap.admin {
            ("нужны права администратора", crate::theme::warn())
        } else if snap.auto {
            ("Auto · защита включена", crate::theme::ok())
        } else {
            ("ручной режим", crate::theme::text_faint())
        };
        let status_x = full.left() + 150.0;
        painter.circle_filled(
            egui::pos2(status_x, full.center().y),
            3.0,
            status.1.gamma_multiply(0.9),
        );
        painter.text(
            egui::pos2(status_x + 10.0, full.center().y),
            egui::Align2::LEFT_CENTER,
            status.0,
            egui::FontId::proportional(11.5),
            status.1.gamma_multiply(0.9),
        );

        // Линия-разделитель под заголовком окна (Fluent).
        painter.line_segment(
            [
                egui::pos2(full.left(), full.bottom() - 0.5),
                egui::pos2(full.right(), full.bottom() - 0.5),
            ],
            egui::Stroke::new(1.0_f32, crate::theme::stroke()),
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if window_button(ui, Caption::Close, self.maximized) {
                if self.cfg.ui.close_to_tray {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                } else {
                    self.allow_close = true;
                    self.handle.send(Command::Shutdown);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            if window_button(ui, Caption::Maximize, self.maximized) {
                self.maximized = !self.maximized;
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(self.maximized));
            }
            if window_button(ui, Caption::Minimize, self.maximized) {
                // Тире — обычное сворачивание в панель задач, не в трей.
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let collapsed = self.nav_collapsed;
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.add_space(if collapsed { 4.0 } else { 2.0 });
            let (icon, tip) = if collapsed {
                (crate::ui::widgets::Icon::ChevronRight, "Развернуть панель")
            } else {
                (crate::ui::widgets::Icon::ChevronLeft, "Свернуть до иконок")
            };
            if crate::ui::widgets::icon_button(ui, icon, 30.0, tip) {
                self.nav_collapsed = !collapsed;
                self.cfg.ui.nav_collapsed = self.nav_collapsed;
                self.handle
                    .send(Command::SaveConfig(Box::new(self.cfg.clone())));
            }
            if !collapsed {
                ui.label(
                    egui::RichText::new("РАЗДЕЛЫ")
                        .size(10.5)
                        .color(crate::theme::text_faint()),
                );
            }
        });
        ui.add_space(6.0);

        ui.spacing_mut().item_spacing.y = 2.0;
        for screen in Screen::ALL {
            if crate::ui::widgets::nav_item_state(
                ui,
                self.screen == screen,
                screen.icon(),
                screen.title(),
                collapsed,
            ) {
                self.screen = screen;
            }
        }

        // Внизу — только «Настройки»: журнал и служебная информация живут внутри.
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(2.0);
            if crate::ui::widgets::nav_item_state(
                ui,
                self.screen == Screen::Settings,
                Screen::Settings.icon(),
                Screen::Settings.title(),
                collapsed,
            ) {
                self.screen = Screen::Settings;
            }
            ui.add_space(6.0);
        });
    }

    /// Полоса активности внизу: показывается только когда что-то происходит,
    /// чтобы не занимать место постоянной строкой состояния.
    fn activity_strip(&self, ui: &mut egui::Ui) {
        let snap = self.handle.snapshot();
        let mut text: Option<(String, Option<f32>, bool)> = None;
        if let Some(install) = &snap.install {
            if install.active {
                text = Some((
                    format!("{} · {}", install.component, install.message),
                    Some(install.percent),
                    install.error.is_some(),
                ));
            }
        }
        if text.is_none() {
            let state = |sys: &crate::core::runtime::Subsystem, name: &str| match sys.state {
                crate::core::runtime::SubState::Starting => Some(format!("Запускаю {name}…")),
                crate::core::runtime::SubState::Stopping => Some(format!("Останавливаю {name}…")),
                _ => None,
            };
            text = state(&snap.vpn, "VPN")
                .or_else(|| state(&snap.dpi, "Zapret"))
                .or_else(|| state(&snap.tg, "TgWsProxy"))
                .map(|t| (t, None, false));
        }
        if text.is_none() && snap.probing {
            text = Some(("Проверяю сервисы…".into(), None, false));
        }
        if text.is_none() && snap.bench.running {
            text = Some(("Подбираю лучший сервер…".into(), None, false));
        }
        let Some((label, percent, error)) = text else {
            // Нижняя полоса всегда занимает одно и то же место: иначе её
            // появление сдвигает весь экран вверх-вниз.
            let (idle, color) = if snap.auto {
                ("Auto следит за сетью", crate::theme::ok())
            } else if snap.want_vpn || snap.want_dpi || snap.want_tg {
                ("Ручной режим", crate::theme::text_dim())
            } else {
                ("Защита выключена", crate::theme::text_faint())
            };
            ui.horizontal(|ui| {
                ui.add_space(2.0);
                crate::ui::widgets::draw_icon(
                    ui.painter(),
                    egui::Rect::from_min_size(ui.cursor().min, egui::vec2(13.0, 13.0)),
                    crate::ui::widgets::Icon::Shield,
                    color,
                );
                ui.add_space(18.0);
                ui.label(egui::RichText::new(idle).size(11.5).color(color));
            });
            return;
        };
        let color = if error { crate::theme::danger() } else { crate::theme::text_dim() };
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.0).color(crate::theme::accent()));
            ui.add_space(6.0);
            ui.label(egui::RichText::new(label).size(12.0).color(color));
            if let Some(p) = percent {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::ProgressBar::new(p)
                            .fill(if error {
                                crate::theme::danger()
                            } else {
                                crate::theme::accent()
                            })
                            .desired_width(180.0)
                            .desired_height(4.0),
                    );
                });
            }
        });
    }

    fn content(&mut self, ui: &mut egui::Ui) {
        let snapshot = self.handle.snapshot();
        let screen = self.screen;
        // Черновик настроек не должен переживать уход с экрана: иначе он
        // затрёт изменения, сделанные на отдельных экранах VPN/Zapret/TgWsProxy.
        if screen != Screen::Settings {
            self.inputs.settings = None;
        }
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
            Screen::Zapret => crate::ui::zapret::show(ui, &mut ctx),
            Screen::Tgws => crate::ui::tgws::show(ui, &mut ctx),
            Screen::Services => crate::ui::services::show(ui, &mut ctx),
            Screen::Settings => crate::ui::settings::show(ui, &mut ctx),
            Screen::Logs => crate::ui::logs::show(ui, &mut ctx),
        }
    }

    /// Баннер «пропал интернет»: называет причину и предлагает одно действие.
    fn net_banner(&self, ui: &mut egui::Ui) {
        let snap = self.handle.snapshot();
        if snap.online {
            return;
        }
        let cause = snap.cause.unwrap_or(crate::core::runtime::NetCause::Unknown);
        let danger = crate::theme::danger();
        egui::Frame::new()
            .fill(crate::theme::tint(danger, 26))
            .stroke(egui::Stroke::new(1.0_f32, crate::theme::tint(danger, 90)))
            .corner_radius(egui::CornerRadius::same(crate::theme::RADIUS_CARD))
            .inner_margin(egui::Margin::symmetric(14, 9))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    crate::ui::widgets::draw_icon(
                        ui.painter(),
                        egui::Rect::from_min_size(ui.cursor().min, egui::vec2(16.0, 16.0)),
                        crate::ui::widgets::Icon::Globe,
                        danger,
                    );
                    ui.add_space(22.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "Интернет недоступен · {}",
                                cause.text()
                            ))
                            .size(12.5)
                            .color(crate::theme::text()),
                        );
                        ui.label(
                            egui::RichText::new(match cause {
                                crate::core::runtime::NetCause::Warp => {
                                    "WARP забирает трафик или DNS. Выключите его — остальные сервисы продолжат работать."
                                }
                                crate::core::runtime::NetCause::Cable => {
                                    "Проверьте кабель, Wi-Fi и роутер."
                                }
                                crate::core::runtime::NetCause::Vpn => {
                                    "Попробуйте другой сервер или выключите VPN."
                                }
                                crate::core::runtime::NetCause::Dns => {
                                    "Проверьте DNS или выключите WARP/VPN и повторите проверку."
                                }
                                crate::core::runtime::NetCause::Unknown => {
                                    "Запустите проверку ещё раз или перезапустите роутер."
                                }
                            })
                            .size(11.0)
                            .color(crate::theme::text_faint()),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Проверить снова")
                                        .size(12.0)
                                        .color(crate::theme::text()),
                                )
                                .fill(crate::theme::card_hover())
                                .stroke(egui::Stroke::new(1.0_f32, crate::theme::stroke_strong()))
                                .corner_radius(egui::CornerRadius::same(crate::theme::RADIUS_CONTROL))
                                .min_size(egui::vec2(0.0, 28.0)),
                            )
                            .clicked()
                        {
                            self.handle.send(Command::ProbeNow);
                        }
                        if cause == crate::core::runtime::NetCause::Warp {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Выключить WARP")
                                            .size(12.0)
                                            .color(crate::theme::on_accent()),
                                    )
                                    .fill(danger)
                                    .stroke(egui::Stroke::NONE)
                                    .corner_radius(egui::CornerRadius::same(crate::theme::RADIUS_CONTROL))
                                    .min_size(egui::vec2(0.0, 28.0)),
                                )
                                .clicked()
                            {
                                self.handle.send(Command::SetWarp(false));
                            }
                        }
                    });
                });
            });
        ui.add_space(10.0);
    }

    /// Баннер конфликта с WARP: VPN включён, но приостановлен, пока чужой
    /// туннель забирает маршруты. WARP сами не выключаем — только предлагаем.
    fn warp_banner(&self, ui: &mut egui::Ui) {
        let snap = self.handle.snapshot();
        if !snap.warp_connected || !snap.want_vpn {
            return;
        }
        let warn = crate::theme::warn();
        egui::Frame::new()
            .fill(crate::theme::tint(warn, 22))
            .stroke(egui::Stroke::new(1.0_f32, crate::theme::tint(warn, 80)))
            .corner_radius(egui::CornerRadius::same(crate::theme::RADIUS_CARD))
            .inner_margin(egui::Margin::symmetric(14, 9))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    crate::ui::widgets::draw_icon(
                        ui.painter(),
                        egui::Rect::from_min_size(ui.cursor().min, egui::vec2(16.0, 16.0)),
                        crate::ui::widgets::Icon::Globe,
                        warn,
                    );
                    ui.add_space(22.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("Cloudflare WARP включён · VPN на паузе")
                                .size(12.5)
                                .color(crate::theme::text()),
                        );
                        ui.label(
                            egui::RichText::new(
                                "WARP забирает маршруты, и туннели конфликтуют. BLOKIROVKA не выключает WARP сама.",
                            )
                            .size(11.0)
                            .color(crate::theme::text_faint()),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Выключить WARP")
                                        .size(12.0)
                                        .color(crate::theme::on_accent()),
                                )
                                .fill(warn)
                                .stroke(egui::Stroke::NONE)
                                .corner_radius(egui::CornerRadius::same(
                                    crate::theme::RADIUS_CONTROL,
                                ))
                                .min_size(egui::vec2(0.0, 28.0)),
                            )
                            .clicked()
                        {
                            self.handle.send(Command::SetWarp(false));
                        }
                    });
                });
            });
        ui.add_space(10.0);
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
                    .fill(crate::theme::card())
                    .stroke(egui::Stroke::new(1.0_f32, crate::theme::stroke_strong()))
                    .corner_radius(egui::CornerRadius::same(crate::theme::RADIUS_CARD))
                    .inner_margin(egui::Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(text)
                                .size(12.5)
                                .color(crate::theme::text()),
                        );
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Тема Windows может смениться на лету: перечитываем и переустанавливаем
        // палитру, чтобы окно и трей не оставались в старой теме.
        if crate::theme::refresh_theme() {
            crate::theme::reapply(ctx);
        }

        // Боковые кнопки мыши — назад/вперёд, как в браузере.
        if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1)) {
            self.go_back();
        }
        if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra2)) {
            self.go_forward();
        }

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
                    .fill(crate::theme::bg_raised())
                    .inner_margin(egui::Margin::symmetric(0, 0)),
            )
            .show(ctx, |ui| self.titlebar(ui, ctx));

        egui::TopBottomPanel::bottom("activity")
            .exact_height(26.0)
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::bg_raised())
                    .inner_margin(egui::Margin::symmetric(16, 0)),
            )
            .show(ctx, |ui| {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    self.activity_strip(ui);
                });
            });

        egui::SidePanel::left("nav")
            .exact_width(if self.nav_collapsed {
                crate::theme::NAV_W_COLLAPSED
            } else {
                crate::theme::NAV_W
            })
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::bg_raised())
                    .inner_margin(egui::Margin::symmetric(12, 12)),
            )
            .show(ctx, |ui| self.sidebar(ui));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::bg())
                    .inner_margin(egui::Margin::symmetric(24, 14)),
            )
            .show(ctx, |ui| {
                self.net_banner(ui);
                self.warp_banner(ui);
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

        // Запоминаем переходы, чтобы боковые кнопки мыши работали как в браузере.
        if self.screen != self.history[self.history_pos] {
            self.history.truncate(self.history_pos + 1);
            self.history.push(self.screen);
            self.history_pos = self.history.len() - 1;
        }

        self.track_window(ctx);
        self.draw_toast(ctx);
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

impl App {
    fn go_back(&mut self) {
        if self.history_pos > 0 {
            self.history_pos -= 1;
            self.screen = self.history[self.history_pos];
        }
    }

    fn go_forward(&mut self) {
        if self.history_pos + 1 < self.history.len() {
            self.history_pos += 1;
            self.screen = self.history[self.history_pos];
        }
    }

    /// Сохраняет размер и состояние окна после того, как пользователь
    /// закончил его тянуть (пауза 1,2 с), чтобы не писать конфиг на каждый пиксель.
    fn track_window(&mut self, ctx: &egui::Context) {
        let (size, maximized) = ctx.input(|i| {
            (
                i.viewport().outer_rect.map(|r| r.size()),
                i.viewport().maximized.unwrap_or(false),
            )
        });
        if maximized != self.maximized {
            self.maximized = maximized;
            self.size_dirty = Some(Instant::now());
        }
        if !maximized {
            if let Some(size) = size {
                let changed = self
                    .last_size
                    .map_or(true, |s| (s.x - size.x).abs() > 0.5 || (s.y - size.y).abs() > 0.5);
                if changed {
                    self.last_size = Some(size);
                    self.size_dirty = Some(Instant::now());
                }
            }
        }
        let Some(at) = self.size_dirty else {
            return;
        };
        if at.elapsed() < Duration::from_millis(1200) {
            return;
        }
        self.size_dirty = None;
        if let Some(size) = self.last_size {
            self.cfg.ui.window_width = size.x;
            self.cfg.ui.window_height = size.y;
        }
        self.cfg.ui.window_maximized = self.maximized;
        self.handle
            .send(Command::SaveConfig(Box::new(self.cfg.clone())));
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
fn window_button(ui: &mut egui::Ui, kind: Caption, maximized: bool) -> bool {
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
        crate::theme::text_dim()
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
            if maximized {
                // «Восстановить»: два перекрывающихся квадрата, как в Win11.
                let front = egui::Rect::from_min_size(
                    egui::pos2(c.x - 5.0, c.y - 3.0),
                    egui::vec2(8.0, 8.0),
                );
                let back = egui::Rect::from_min_size(
                    egui::pos2(c.x - 2.0, c.y - 6.0),
                    egui::vec2(8.0, 8.0),
                );
                p.rect_stroke(
                    back,
                    egui::CornerRadius::same(1),
                    stroke,
                    egui::StrokeKind::Inside,
                );
                p.rect_stroke(
                    front,
                    egui::CornerRadius::same(1),
                    stroke,
                    egui::StrokeKind::Inside,
                );
            } else {
                p.rect_stroke(
                    egui::Rect::from_center_size(c, egui::vec2(10.0, 10.0)),
                    egui::CornerRadius::same(1),
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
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
