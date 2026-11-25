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
    /// Ширина левой панели: только два состояния — 220 и 64, без перетаскивания.
    nav_width: f32,
    hide_frames: u8,
    /// Окно уже было на экране (или мы сами его скрыли): только тогда можно
    /// пропускать кадры. Нужно, чтобы не остаться с пустым окном, если
    /// заголовок ещё не найден.
    seen_visible: bool,
    history: Vec<Screen>,
    history_pos: usize,
    size_dirty: Option<Instant>,
    last_size: Option<egui::Vec2>,
    /// Когда последний раз читали системную тему (реестр — не на каждый кадр).
    theme_checked: Option<Instant>,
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
        let nav_width = if cfg.ui.nav_collapsed {
            crate::theme::NAV_W_COLLAPSED
        } else {
            crate::theme::NAV_W
        };
        let handle = crate::core::runtime::spawn(cc.egui_ctx.clone(), paths.clone(), cfg.clone());
        let snapshot = handle.snapshot();
        spawn_tray(handle.clone(), tray_state(&snapshot), cc.egui_ctx.clone());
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
            nav_width,
            hide_frames: if start_hidden { 2 } else { 0 },
            seen_visible: !start_hidden,
            history: vec![screen],
            history_pos: 0,
            size_dirty: None,
            last_size: None,
            theme_checked: None,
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
        if crate::theme::shape().title_centered {
            // Apple HIG: заголовок по центру, без логотипа слева.
            painter.text(
                full.center(),
                egui::Align2::CENTER_CENTER,
                "BLOKIROVKA",
                crate::theme::semibold(12.5),
                crate::theme::text(),
            );
        } else {
            let logo_rect = egui::Rect::from_min_size(
                egui::pos2(full.left() + 15.0, full.center().y - 9.0),
                egui::vec2(18.0, 18.0),
            );
            crate::platform::icon::draw_logo(painter, logo_rect);
            painter.text(
                egui::pos2(full.left() + 40.0, full.center().y),
                egui::Align2::LEFT_CENTER,
                "BLOKIROVKA",
                crate::theme::semibold(12.5),
                crate::theme::text(),
            );
        }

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
                    hide_to_tray(ctx);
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
            ui.add_space(14.0);
            self.titlebar_status(ui, &snap);
        });
    }

    /// Состояние и текущая операция в заголовке: нижней полосы больше нет,
    /// поэтому всё, что раньше жило внизу, показывается здесь.
    fn titlebar_status(&self, ui: &mut egui::Ui, snap: &Snapshot) {
        let activity = Self::activity_text(snap);
        if let Some((label, percent, error)) = activity {
            ui.add_space(12.0);
            ui.add(egui::Spinner::new().size(13.0).color(crate::theme::accent()));
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(label)
                    .size(11.5)
                    .color(if error {
                        crate::theme::danger()
                    } else {
                        crate::theme::text_dim()
                    }),
            );
            if let Some(p) = percent {
                ui.add(
                    egui::ProgressBar::new(p)
                        .fill(if error {
                            crate::theme::danger()
                        } else {
                            crate::theme::accent()
                        })
                        .desired_width(90.0)
                        .desired_height(3.0),
                );
            }
            return;
        }

        // Спокойное состояние: короткая подпись, без жирного текста.
        let (text, color) = if !snap.admin {
            ("нужны права", crate::theme::warn())
        } else if snap.auto {
            // Auto управляет всем — значит, всё работает, а не «управляется».
            ("работает", crate::theme::accent())
        } else if snap.want_vpn || snap.want_dpi || snap.want_tg {
            ("ручной режим", crate::theme::text_dim())
        } else {
            ("выключено", crate::theme::text_faint())
        };
        ui.add_space(12.0);
        ui.label(egui::RichText::new(text).size(11.5).color(color));
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        // Панель имеет ровно два состояния: открытая и свёрнутая до иконок.
        let collapsed = self.nav_width < 150.0;
        if crate::theme::glass() {
            // Liquid Glass: панель — отдельный плавающий стеклянный слой,
            // а не полоса во всю высоту окна.
            let rect = ui.max_rect();
            let painter = ui.painter();
            painter.rect(
                rect,
                egui::CornerRadius::same(22),
                crate::theme::glass_fill(),
                egui::Stroke::new(1.0_f32, crate::theme::glass_stroke()),
                egui::StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    egui::pos2(rect.left() + 20.0, rect.top() + 1.0),
                    egui::pos2(rect.right() - 20.0, rect.top() + 1.0),
                ],
                egui::Stroke::new(1.0_f32, crate::theme::glass_highlight()),
            );
            ui.add_space(8.0);
        } else {
            ui.add_space(6.0);
        }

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

        // Внизу — «Настройки» и переключатель панели: журнал и служебная
        // информация живут внутри настроек.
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
            ui.add_space(2.0);
            let (icon, label) = if collapsed {
                (crate::ui::widgets::Icon::ChevronRight, "Развернуть")
            } else {
                (crate::ui::widgets::Icon::ChevronLeft, "Свернуть")
            };
            if crate::ui::widgets::nav_item_state(ui, false, icon, label, collapsed) {
                self.toggle_nav(collapsed);
            }
            ui.add_space(6.0);
        });
    }

    /// Переключение панели между двумя состояниями. Конфиг пишется сразу:
    /// ждать паузы, как при перетаскивании, больше не нужно.
    fn toggle_nav(&mut self, collapsed: bool) {
        self.nav_width = if collapsed {
            crate::theme::NAV_W
        } else {
            crate::theme::NAV_W_COLLAPSED
        };
        self.cfg.ui.nav_width = self.nav_width;
        self.cfg.ui.nav_collapsed = !collapsed;
        self.handle
            .send(Command::SaveConfig(Box::new(self.cfg.clone())));
    }

    /// Что происходит прямо сейчас — для строки в заголовке. `None` — тишина.
    fn activity_text(snap: &Snapshot) -> Option<(String, Option<f32>, bool)> {
        if let Some(install) = &snap.install {
            if install.active {
                return Some((
                    format!("{} · {}", install.component, install.message),
                    Some(install.percent),
                    install.error.is_some(),
                ));
            }
        }
        let state = |sys: &crate::core::runtime::Subsystem, name: &str| match sys.state {
            crate::core::runtime::SubState::Starting => Some(format!("запускаю {name}…")),
            crate::core::runtime::SubState::Stopping => Some(format!("останавливаю {name}…")),
            _ => None,
        };
        if let Some(text) = state(&snap.vpn, "VPN")
            .or_else(|| state(&snap.dpi, "Zapret"))
            .or_else(|| state(&snap.tg, "TgWsProxy"))
        {
            return Some((text, None, false));
        }
        if snap.probing {
            return Some(("проверяю сервисы…".into(), None, false));
        }
        if snap.bench.running {
            return Some(("подбираю сервер…".into(), None, false));
        }
        None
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
            .corner_radius(egui::CornerRadius::same(crate::theme::radius_card()))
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
                                .corner_radius(egui::CornerRadius::same(crate::theme::radius_control()))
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
                                    .corner_radius(egui::CornerRadius::same(crate::theme::radius_control()))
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
    /// В режиме локального прокси WARP не конфликтует и баннера нет.
    fn warp_banner(&self, ui: &mut egui::Ui) {
        let snap = self.handle.snapshot();
        if !snap.warp_connected || snap.warp_proxy.is_some() || !snap.want_vpn {
            return;
        }
        let warn = crate::theme::warn();
        egui::Frame::new()
            .fill(crate::theme::tint(warn, 22))
            .stroke(egui::Stroke::new(1.0_f32, crate::theme::tint(warn, 80)))
            .corner_radius(egui::CornerRadius::same(crate::theme::radius_card()))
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
                                    crate::theme::radius_control(),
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
                    .corner_radius(egui::CornerRadius::same(crate::theme::radius_card()))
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
        // Тема Windows может смениться на лету: перечитываем редко (реестр),
        // чтобы не дёргать его каждый кадр, и переустанавливаем палитру.
        let check_theme = self
            .theme_checked
            .map(|at| at.elapsed() >= Duration::from_secs(2))
            .unwrap_or(true);
        if check_theme {
            self.theme_checked = Some(Instant::now());
            if crate::theme::refresh_theme() {
                crate::theme::reapply(ctx);
            }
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
            if self.hide_frames == 0 {
                schedule_trim();
                // Окно скрыто нами: дальше кадры не нужны.
                self.seen_visible = true;
            }
            ctx.request_repaint();
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            if self.cfg.ui.close_to_tray {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                hide_to_tray(ctx);
            } else {
                self.allow_close = true;
                self.handle.send(Command::Shutdown);
            }
        }

        // Окно в трее: интерфейс не рисуем. Иначе winit продолжает присылать
        // кадры, и после скрытия окно крутит одно ядро на 100% — проверено.
        let visible = crate::platform::winapi::window_visible_by_title("BLOKIROVKA");
        if visible {
            self.seen_visible = true;
        } else if self.seen_visible && self.hide_frames == 0 {
            // В трее кадры не нужны. Важно: не ставим здесь
            // `request_repaint_after` — eframe под ближайший дедлайн включает
            // `ControlFlow::Poll`, а скрытому окну Windows не присылает
            // RedrawRequested, и цикл событий крутится вхолостую на 100% ядра
            // (проверено). Разбудит трей или движок своим request_repaint.
            return;
        }

        let shape = crate::theme::shape();
        let glass = shape.glass;
        crate::theme::paint_window_backdrop(ctx);
        egui::TopBottomPanel::top("titlebar")
            .exact_height(shape.title_h)
            .frame(
                egui::Frame::new()
                    .fill(if glass {
                        egui::Color32::TRANSPARENT
                    } else {
                        crate::theme::bg_raised()
                    })
                    .inner_margin(egui::Margin::symmetric(0, 0)),
            )
            .show(ctx, |ui| self.titlebar(ui, ctx));

        let nav_panel = egui::SidePanel::left("nav")
            .exact_width(self.nav_width)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(if glass {
                        egui::Color32::TRANSPARENT
                    } else {
                        crate::theme::bg_raised()
                    })
                    .inner_margin(egui::Margin::symmetric(shape.nav_pad_x, shape.nav_pad_y)),
            )
            .show(ctx, |ui| self.sidebar(ui));
        let _ = nav_panel;

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(if glass {
                        egui::Color32::TRANSPARENT
                    } else {
                        crate::theme::bg()
                    })
                    .inner_margin(egui::Margin {
                        left: shape.content_pad_x,
                        right: 4,
                        top: shape.content_pad_y,
                        bottom: shape.content_pad_y,
                    }),
            )
            .show(ctx, |ui| {
                crate::theme::paint_backdrop(ui);
                self.net_banner(ui);
                self.warp_banner(ui);
                // Полоса прокрутки появляется только когда содержимое не
                // помещается: на «Обзоре» её быть не должно.
                egui::ScrollArea::vertical()
                    .id_salt("content")
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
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

fn hide_to_tray(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    schedule_trim();
}

/// Через мгновение после скрытия отдаёт рабочие страницы процесса системе.
///
/// У egui+OpenGL почти вся память — куча драйвера видеокарты (на NVIDIA это
/// ~70 МБ даже у пустого окна). В фоне эти страницы не нужны: `EmptyWorkingSet`
/// отправляет их в файл подкачки, в диспетчере задач остаётся несколько
/// мегабайт. Перед вызовом проверяем, что окно всё ещё скрыто: если
/// пользователь успел открыть его снова, страницы только что понадобились бы
/// обратно и первый кадр подвис бы на подкачке.
fn schedule_trim() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(800));
        if !crate::platform::winapi::window_visible_by_title("BLOKIROVKA") {
            crate::platform::winapi::trim_memory();
        }
    });
}

fn spawn_tray(handle: Handle, initial: TrayState, ui_ctx: egui::Context) {
    let state_handle = handle.clone();
    let action_handle = handle;
    let wake_ctx = ui_ctx.clone();
    crate::platform::tray::spawn(
        initial,
        move || tray_state(&state_handle.snapshot()),
        move |action| match action {
            TrayAction::Show => {
                crate::platform::winapi::show_window_by_title("BLOKIROVKA");
                // В трее кадры не рисуются: будим цикл событий, иначе окно
                // покажется со старым содержимым до следующей пробы.
                wake_ctx.request_repaint();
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
                wake_ctx.request_repaint();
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
            crate::theme::overlay(18)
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
