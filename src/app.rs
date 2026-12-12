use std::time::{Duration, Instant};

use eframe::egui;

use crate::core::config::{AppConfig, HotkeysConfig, Paths};
use crate::core::runtime::{Command, Handle, Snapshot};
use crate::platform::hotkeys::{HotkeyAction, HotkeysHandle};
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
    /// Ширина левой панели: только два состояния - 220 и 64, без перетаскивания.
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
    /// Когда последний раз читали системную тему (реестр - не на каждый кадр).
    theme_checked: Option<Instant>,
    /// Скругление и рамку окна через DWM ставим один раз, когда окно уже есть.
    frame_styled: bool,
    /// Открыт экран диагностики - движок собирает тяжёлые метрики только тогда.
    watching_metrics: bool,
    /// Окно уже видели видимым. Пока это так, `FindWindow` каждый кадр не нужен:
    /// спрятать окно можем только мы сами.
    window_visible: bool,
    was_minimized: bool,
    last_input_at: Instant,
    startup_trimmed: bool,
    last_trim_at: Instant,
    nav_trim_at: Option<Instant>,
    last_paint_at: Instant,
    last_wheel_at: Instant,
    /// Номер последнего показанного уведомления «Починить интернет».
    last_repair_seq: u64,
    /// Плавная анимация смены раздела.
    transition_screen: Screen,
    transition_at: Instant,
    /// Отслеживание смены подвкладки и плавный сброс скролла.
    last_subtab_key: (Screen, usize),
    last_scroll_y: f32,
    scroll_reset_from: Option<(f32, Instant)>,
    hotkeys: HotkeysHandle,
    applied_hotkeys: HotkeysConfig,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        paths: Paths,
        cfg: AppConfig,
        start_hidden: bool,
        start_page: Option<(Screen, Option<usize>)>,
    ) -> Self {
        crate::i18n::set(cfg.ui.language);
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
        let hotkeys = spawn_hotkeys(handle.clone(), cfg.ui.hotkeys.clone(), cc.egui_ctx.clone());
        let applied_hotkeys = cfg.ui.hotkeys.clone();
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
        schedule_trim();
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
            frame_styled: false,
            watching_metrics: false,
            window_visible: false,
            was_minimized: start_hidden,
            last_input_at: Instant::now(),
            startup_trimmed: false,
            last_trim_at: Instant::now(),
            nav_trim_at: None,
            last_paint_at: Instant::now() - Duration::from_secs(1),
            last_wheel_at: Instant::now() - Duration::from_secs(1),
            last_repair_seq: 0,
            transition_screen: screen,
            transition_at: Instant::now() - Duration::from_secs(1),
            last_subtab_key: (screen, tab.unwrap_or(0)),
            last_scroll_y: 0.0,
            scroll_reset_from: None,
            hotkeys,
            applied_hotkeys,
        }
    }

    fn titlebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let full = ui.max_rect();
        let controls = 150.0;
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
        // Заголовок окна - компактная 38 px полоса: знак 1-в-1 из панели задач и название.
        let logo_rect = egui::Rect::from_min_size(
            egui::pos2(full.left() + 16.0, (full.center().y - 10.0).round()),
            egui::vec2(20.0, 20.0),
        );
        crate::platform::icon::draw_logo(ui.ctx(), painter, logo_rect);
        crate::platform::icon::draw_wordmark(
            painter,
            full.left() + 44.0,
            full.center().y,
            13.5,
            crate::theme::text(),
        );

        if let Some(real_max) = ctx
            .input(|i| i.viewport().maximized)
            .or_else(|| crate::platform::winapi::is_window_maximized_by_title("BLOKIROVKA"))
        {
            self.maximized = real_max;
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if window_button(ui, Caption::Close, self.maximized) {
                if self.cfg.ui.close_to_tray {
                    self.hide_frames = 3;
                    self.seen_visible = true;
                    self.window_visible = false;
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
                // Тире - обычное сворачивание в панель задач, не в трей.
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
        });
    }

    /// Состояние и текущая операция в заголовке: нижней полосы больше нет,
    /// поэтому всё, что раньше жило внизу, показывается здесь.
    fn titlebar_status(&self, ui: &mut egui::Ui, snap: &Snapshot) {
        // Пропал интернет - это важнее любой текущей операции: пишем прямо в
        // заголовок, а не отдельной полосой, которая съедает высоту экрана.
        // Причина появляется только после реальной пробы: до неё `online`
        // ещё false, и красная плашка на старте была бы ложной тревогой.
        if !snap.online {
            let Some(cause) = snap.cause else {
                if snap.probing {
                    ui.add_space(12.0);
                    crate::ui::widgets::spinner(ui, 13.0, crate::theme::text_faint());
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(crate::i18n::tr("проверяю сеть…"))
                            .size(11.5)
                            .color(crate::theme::text_faint()),
                    );
                }
                return;
            };
            let danger = crate::theme::danger();
            ui.add_space(12.0);
            if snap.probing {
                crate::ui::widgets::spinner(ui, 13.0, danger);
                ui.add_space(6.0);
            }
            let cause_txt = crate::i18n::tr(cause.text());
            let button = egui::Button::new(
                egui::RichText::new(format!("{} · {}", crate::i18n::tr("Интернет недоступен"), cause_txt))
                    .size(11.5)
                    .color(danger),
            )
            .fill(crate::theme::tint(danger, 20))
            .stroke(egui::Stroke::new(1.0_f32, crate::theme::tint(danger, 80)))
            .corner_radius(egui::CornerRadius::same(crate::theme::radius_control()))
            .min_size(egui::vec2(0.0, 24.0));
            let resp = ui
                .add(button)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(crate::i18n::tr(match cause {
                    crate::core::runtime::NetCause::Warp => {
                        "WARP забирает трафик или DNS. Выключите его - остальные сервисы продолжат работать."
                    }
                    crate::core::runtime::NetCause::Cable => "Проверьте кабель, Wi-Fi и роутер.",
                    crate::core::runtime::NetCause::Vpn => {
                        "Попробуйте другой сервер или выключите VPN."
                    }
                    crate::core::runtime::NetCause::Dns => {
                        "Проверьте DNS или выключите WARP/VPN и повторите проверку."
                    }
                    crate::core::runtime::NetCause::Captive => {
                        "Откройте браузер и пройдите страницу входа в сеть (Wi-Fi / провайдер)."
                    }
                    crate::core::runtime::NetCause::Isp => {
                        "Роутер и локальная сеть подключены, но внешний канал не отвечает - проблема на стороне провайдера."
                    }
                    crate::core::runtime::NetCause::ForeignVpn => {
                        "Другой VPN (Happ и т.п.) забрал интернет себе. Кнопка «Починить» отключит его."
                    }
                    crate::core::runtime::NetCause::Unknown => {
                        "Нажмите, чтобы проверить сеть ещё раз."
                    }
                }));
            if resp.clicked() {
                self.handle.send(Command::ProbeNow);
            }
            ui.add_space(5.0);
            crate::ui::widgets::status_dot(ui, danger);
            return;
        }

        let activity = Self::activity_text(snap);
        if let Some((label, percent, error)) = activity {
            ui.add_space(12.0);
            crate::ui::widgets::spinner(ui, 13.0, crate::theme::accent());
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

        // Спокойное состояние в шапке не подписываем: «точка + работает»
        // читалось как индикатор из панели задач. Одно слово живёт в нижней
        // крупной строкой состояния на «Обзоре».
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, open_t: f32) {
        let collapsed = self.cfg.ui.nav_collapsed;

        // Одинаковые отступы сверху и снизу в обоих состояниях: иконки не скачут по Y.
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        for screen in Screen::ALL {
            if crate::ui::widgets::nav_item_animated(
                ui,
                self.screen == screen,
                screen.icon(),
                crate::i18n::tr(screen.title()),
                open_t,
            ) {
                self.screen = screen;
            }
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(4.0);
            let (icon, label) = if collapsed {
                (crate::ui::widgets::Icon::ChevronRight, crate::i18n::tr("Развернуть"))
            } else {
                (crate::ui::widgets::Icon::ChevronLeft, crate::i18n::tr("Свернуть"))
            };
            if crate::ui::widgets::nav_item_animated(ui, false, icon, label, open_t) {
                self.toggle_nav(collapsed);
            }
            ui.add_space(3.0);
            if crate::ui::widgets::nav_item_animated(
                ui,
                self.screen == Screen::Settings,
                Screen::Settings.icon(),
                crate::i18n::tr(Screen::Settings.title()),
                open_t,
            ) {
                self.screen = Screen::Settings;
            }
            ui.add_space(4.0);
        });
    }

    /// Переключение панели между двумя состояниями (с плавной анимацией в update).
    fn toggle_nav(&mut self, collapsed: bool) {
        let next_collapsed = !collapsed;
        self.cfg.ui.nav_collapsed = next_collapsed;
        self.cfg.ui.nav_width = if next_collapsed {
            crate::theme::NAV_W_COLLAPSED
        } else {
            crate::theme::NAV_W
        };
        // Сохраняем только геометрию UI, не затрагивая VPN и Zapret.
        self.handle.send(Command::SaveUiLayout {
            nav_collapsed: self.cfg.ui.nav_collapsed,
            nav_width: self.cfg.ui.nav_width,
            window_width: self.cfg.ui.window_width,
            window_height: self.cfg.ui.window_height,
            window_maximized: self.cfg.ui.window_maximized,
        });
    }

    /// Что происходит прямо сейчас - для строки в заголовке. `None` - тишина.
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
            crate::core::runtime::SubState::Starting => Some(crate::i18n::tr_dyn(&format!("запускаю {name}…")).into_owned()),
            crate::core::runtime::SubState::Stopping => Some(crate::i18n::tr_dyn(&format!("останавливаю {name}…")).into_owned()),
            _ => None,
        };
        if let Some(text) = state(&snap.vpn, "VPN")
            .or_else(|| state(&snap.dpi, "Zapret"))
            .or_else(|| state(&snap.tg, "TgWsProxy"))
        {
            return Some((text, None, false));
        }
        if snap.bench.running {
            return Some((crate::i18n::tr("подбираю сервер…").into(), None, false));
        }
        None
    }

    fn content(&mut self, ui: &mut egui::Ui) {
        let snapshot = self.handle.snapshot();
        // Списки, которыми владеет движок: интерфейс показывает свежую копию и
        // отдаёт её же при сохранении. Иначе сохранение настроек затирало бы
        // домены и маршруты, добавленные сенсором, а экран их не показывал.
        let hold_vpn = self
            .inputs
            .vpn_sync_hold_until
            .is_some_and(|t| t > Instant::now());
        if !hold_vpn {
            sync_list(&mut self.cfg.vpn.split_domains, &snapshot.split_domains);
        }
        sync_list(&mut self.cfg.vpn.split_ips, &snapshot.split_ips);
        sync_list(&mut self.cfg.vpn.split_processes, &snapshot.split_processes);
        sync_list(&mut self.cfg.vpn.bypass_processes, &snapshot.bypass_processes);
        let hold_dpi = self
            .inputs
            .dpi_sync_hold_until
            .is_some_and(|t| t > Instant::now());
        if !hold_dpi {
            sync_list(&mut self.cfg.dpi.hostlist_extra, &snapshot.hostlist_extra);
            sync_list(&mut self.cfg.dpi.hostlist_exclude, &snapshot.hostlist_exclude);
        }
        if self.screen != self.transition_screen {
            match self.transition_screen {
                Screen::Vpn => self.inputs.vpn_tab = 0,
                Screen::Zapret => self.inputs.zapret_tab = 0,
                Screen::Tgws => self.inputs.tg_tab = 0,
                Screen::Settings => self.inputs.settings_tab = 0,
                _ => {}
            }
            self.transition_screen = self.screen;
            self.transition_at = Instant::now();
        }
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
            Screen::Zapret => crate::ui::zapret::show(ui, &mut ctx),
            Screen::Tgws => crate::ui::tgws::show(ui, &mut ctx),
            Screen::Services => crate::ui::services::show(ui, &mut ctx),
            Screen::Settings => crate::ui::settings::show(ui, &mut ctx),
            Screen::Logs => crate::ui::logs::show(ui, &mut ctx),
        }
    }

    /// Баннер конфликта с WARP: VPN включён, но приостановлен, пока чужой
    /// туннель забирает маршруты. WARP сами не выключаем - только предлагаем.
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
                            egui::RichText::new(crate::i18n::tr("Cloudflare WARP включён · VPN на паузе"))
                                .size(12.5)
                                .color(crate::theme::text()),
                        );
                        ui.label(
                            egui::RichText::new(
                                crate::i18n::tr("WARP забирает маршруты, и туннели конфликтуют. BLOKIROVKA не выключает WARP сама."),
                            )
                            .size(11.0)
                            .color(crate::theme::text_faint()),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(crate::i18n::tr("Выключить WARP"))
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
            .map(|(_, at)| at.elapsed() > Duration::from_secs(6))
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
                        ui.set_max_width(380.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(text)
                                    .size(12.5)
                                    .color(crate::theme::text()),
                            )
                            .wrap(),
                        );
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(350));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.cfg.ui.hotkeys != self.applied_hotkeys {
            self.applied_hotkeys = self.cfg.ui.hotkeys.clone();
            self.hotkeys.update(&self.applied_hotkeys);
        }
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
                crate::platform::winapi::apply_tray_menu_theme(crate::theme::is_light());
                // Рамка и режим DWM тоже зависят от светлой/тёмной стороны.
                self.frame_styled = false;
            }
        }

        // Боковые кнопки мыши - назад/вперёд, как в браузере.
        if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1)) {
            self.go_back();
        }
        if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra2)) {
            self.go_forward();
        }

        // Ускоряем прокрутку колёсиком во всём приложении (~2.8x), чтобы длинные
        // списки серверов, доменов и логов пролистывались быстро и отзывчиво.
        ctx.input_mut(|i| {
            i.raw_scroll_delta *= 2.8;
            i.smooth_scroll_delta *= 2.8;
        });

        // У окна без системной рамки нет своих зон изменения размера - рисуем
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
                self.window_visible = false;
            }
            ctx.request_repaint();
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            if self.cfg.ui.close_to_tray {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.hide_frames = 3;
                self.seen_visible = true;
                self.window_visible = false;
                hide_to_tray(ctx);
            } else {
                self.allow_close = true;
                self.handle.send(Command::Shutdown);
            }
        }

        // Окно в трее: интерфейс не рисуем. Иначе winit продолжает присылать
        // кадры, и после скрытия окно крутит одно ядро на 100% - проверено.
        // Пока активен hide_frames (прячем окно в трей/при --silent), не фиксируем
        // window_visible = true: иначе после hide_frames == 0 флаг застрянет в true.
        let visible = if self.hide_frames > 0 {
            self.window_visible = false;
            false
        } else if self.window_visible {
            if self.last_paint_at.elapsed() >= Duration::from_millis(500) {
                let real = crate::platform::winapi::window_visible_by_title("BLOKIROVKA");
                self.window_visible = real;
                real
            } else {
                true
            }
        } else {
            let visible = crate::platform::winapi::window_visible_by_title("BLOKIROVKA");
            self.window_visible = visible;
            if visible {
                self.frame_styled = false;
                self.last_input_at = Instant::now();
                self.handle.send(Command::CheckAppUpdate { manual: false });
            }
            visible
        };
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if minimized && !self.was_minimized {
            schedule_trim();
        }
        self.was_minimized = minimized;
        self.handle.set_window_visible(visible && !minimized);

        let had_input = ctx.input(|i| {
            i.pointer.any_pressed()
                || i.pointer.any_released()
                || i.events
                    .iter()
                    .any(|e| !matches!(e, egui::Event::PointerMoved(_)))
        });
        let nav_trim_due = self
            .nav_trim_at
            .is_some_and(|at| Instant::now() >= at);
        if had_input {
            self.last_input_at = Instant::now();
        } else if visible
            && !minimized
            && (nav_trim_due
                || (!self.startup_trimmed
                    && self.last_trim_at.elapsed() >= Duration::from_millis(500)))
        {
            self.startup_trimmed = true;
            self.nav_trim_at = None;
            self.last_trim_at = Instant::now();
            std::thread::spawn(|| {
                crate::platform::winapi::trim_memory();
            });
        }

        if visible {
            self.seen_visible = true;
            if !self.frame_styled {
                // Windows 11 сам скругляет окно и рисует тонкую рамку, если
                // попросить; на Windows 10 вызов просто ничего не делает.
                crate::platform::winapi::apply_window_frame(crate::theme::is_light());
                self.frame_styled = true;
            }
            if !minimized && self.hide_frames == 0 {
                self.last_paint_at = Instant::now();
            }
        } else if self.seen_visible && self.hide_frames == 0 {
            // В трее кадры не нужны. Важно: не ставим здесь
            // `request_repaint_after` - eframe под ближайший дедлайн включает
            // `ControlFlow::Poll`, а скрытому окну Windows не присылает
            // RedrawRequested, и цикл событий крутится вхолостую на 100% ядра
            // (проверено). Разбудит трей или движок своим request_repaint.
            self.window_visible = false;
            return;
        }

        let shape = crate::theme::shape();
        egui::TopBottomPanel::top("titlebar")
            .exact_height(shape.title_h)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::bg())
                    .inner_margin(egui::Margin::symmetric(0, 0)),
            )
            .show(ctx, |ui| self.titlebar(ui, ctx));

        let open_t = ctx.animate_bool_with_time(
            egui::Id::new("nav_expand"),
            !self.cfg.ui.nav_collapsed,
            0.22,
        );
        let ease_t = open_t * open_t * (3.0 - 2.0 * open_t);
        self.nav_width = egui::lerp(
            crate::theme::NAV_W_COLLAPSED..=crate::theme::NAV_W,
            ease_t,
        );
        let nav_panel = egui::SidePanel::left("nav")
            .exact_width(self.nav_width)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::bg())
                    .inner_margin(egui::Margin::symmetric(shape.nav_pad_x, shape.nav_pad_y)),
            )
            .show(ctx, |ui| self.sidebar(ui, ease_t));
        let _ = nav_panel;

        let snap = self.handle.snapshot();
        if let Some((seq, ref msg)) = snap.repair_notice {
            if seq != self.last_repair_seq {
                self.last_repair_seq = seq;
                self.toast = Some((msg.clone(), Instant::now()));
            }
        }

        // На большом/полноэкранном окне даём контенту шире раскрываться, оставляя
        // аккуратные поля по бокам внутри ScrollArea (тогда полоса прокрутки у правого края).
        let inner_w = (ctx.screen_rect().width() - self.nav_width).max(320.0);
        let side_pad = ((inner_w - 1320.0) * 0.5).clamp(24.0, 120.0);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::bg())
                    .inner_margin(egui::Margin {
                        left: 0,
                        right: 0,
                        top: 0,
                        bottom: 0,
                    }),
            )
            .show(ctx, |ui| {
                // Чистый ровный фон без обрезанных сверху пятен.
                // Единая S-образная скруглённая граница панели: снизу у «Свернуть» скруглена
                // влево к краю сайдбара, а сверху - вправо над рабочей зоной.
                {
                    let screen = ctx.screen_rect();
                    let bx = self.nav_width + 0.5;
                    let ty = shape.title_h + 0.5;
                    let by = screen.bottom() - 0.5;
                    let r = 14.0_f32;
                    let mut bp = ctx.layer_painter(ui.layer_id());
                    bp.set_clip_rect(screen);

                    // Приглушаем фоновое свечение за внешним верхним скруглённым уголком.
                    let bg = crate::theme::bg();
                    let top_cx = bx + r;
                    let top_cy = ty + r;
                    let mut top_cut = Vec::with_capacity(17);
                    top_cut.push(egui::pos2(bx - 0.5, ty - 0.5));
                    for i in 0..=14 {
                        let a = std::f32::consts::PI
                            + std::f32::consts::FRAC_PI_2 * (i as f32 / 14.0);
                        top_cut.push(egui::pos2(top_cx + r * a.cos(), top_cy + r * a.sin()));
                    }
                    bp.add(egui::epaint::PathShape::convex_polygon(
                        top_cut,
                        bg,
                        egui::Stroke::NONE,
                    ));

                    let bot_cx = (bx - r).max(screen.left() + 0.5);
                    let bot_cy = by - r;
                    let mut pts = Vec::with_capacity(34);
                    pts.push(egui::pos2(screen.left() + 0.5, by));
                    for i in 0..=14 {
                        let a = std::f32::consts::FRAC_PI_2
                            * (1.0 - i as f32 / 14.0);
                        pts.push(egui::pos2(bot_cx + r * a.cos(), bot_cy + r * a.sin()));
                    }
                    for i in 0..=14 {
                        let a = std::f32::consts::PI
                            + std::f32::consts::FRAC_PI_2 * (i as f32 / 14.0);
                        pts.push(egui::pos2(top_cx + r * a.cos(), top_cy + r * a.sin()));
                    }
                    pts.push(egui::pos2(screen.right(), ty));
                    let mut fg_bp = ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Foreground,
                        egui::Id::new("nav_s_border"),
                    ));
                    fg_bp.set_clip_rect(screen);
                    fg_bp.add(egui::epaint::PathShape::line(
                        pts,
                        egui::Stroke::new(1.0_f32, crate::theme::stroke()),
                    ));
                }
                let cur_subtab = match self.screen {
                    Screen::Vpn => self.inputs.vpn_tab,
                    Screen::Zapret => self.inputs.zapret_tab,
                    Screen::Tgws => self.inputs.tg_tab,
                    Screen::Settings => self.inputs.settings_tab,
                    _ => 0,
                };
                if (self.screen, cur_subtab) != self.last_subtab_key {
                    self.last_subtab_key = (self.screen, cur_subtab);
                    self.nav_trim_at = Some(Instant::now() + Duration::from_millis(250));
                    if self.screen == Screen::Vpn
                        && cur_subtab == 0
                        && self.cfg.vpn.auto_ping_on_open
                        && self
                            .inputs
                            .vpn_last_auto_ping
                            .is_none_or(|t| t.elapsed() >= Duration::from_secs(90))
                    {
                        self.inputs.vpn_last_auto_ping = Some(Instant::now());
                        self.handle.send(Command::PingNow);
                    }
                    if self.last_scroll_y > 2.0 {
                        self.scroll_reset_from = Some((self.last_scroll_y, Instant::now()));
                    }
                }
                if self.screen == Screen::Home {
                    let snapshot = self.handle.snapshot();
                    let mut repair_ctx = UiCtx {
                        snap: &snapshot,
                        cfg: &mut self.cfg,
                        handle: &self.handle,
                        inputs: &mut self.inputs,
                        paths: &self.paths,
                        nav: &mut self.screen,
                        toast: &mut self.toast,
                    };
                    egui::TopBottomPanel::bottom("home_repair_bar")
                        .show_separator_line(false)
                        .frame(
                            egui::Frame::new()
                                .fill(crate::theme::bg())
                                .inner_margin(egui::Margin {
                                    left: side_pad as i8,
                                    right: side_pad as i8,
                                    top: 6,
                                    bottom: 14,
                                }),
                        )
                        .show_inside(ui, |ui| {
                            crate::ui::home::repair_footer(ui, &mut repair_ctx);
                        });
                }
                let mut scroll_area = egui::ScrollArea::vertical()
                    .id_salt("content")
                    .scroll_source(egui::scroll_area::ScrollSource {
                        drag: false,
                        ..egui::scroll_area::ScrollSource::ALL
                    })
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                    .auto_shrink([false, false]);
                if let Some((from_y, started)) = self.scroll_reset_from {
                    let p = (started.elapsed().as_secs_f32() / 0.12).clamp(0.0, 1.0);
                    let ease = p * p * (3.0 - 2.0 * p);
                    let y = from_y * (1.0 - ease);
                    scroll_area = scroll_area.vertical_scroll_offset(y);
                    if p >= 1.0 {
                        self.scroll_reset_from = None;
                    } else {
                        ctx.request_repaint_after(Duration::from_millis(33));
                    }
                }
                let out = ui
                    .scope(|ui| {
                        // Плавающий скроллбар внутри правого поля: контент не сдвигается влево
                        // на прокручиваемых вкладках (например, «Домены»), поля слева и справа равны.
                        ui.spacing_mut().scroll.floating = true;
                        ui.spacing_mut().scroll.bar_outer_margin = 4.0;
                        scroll_area.show(ui, |ui| {
                            egui::Frame::new()
                                .inner_margin(egui::Margin {
                                    left: side_pad as i8,
                                    right: side_pad as i8,
                                    top: shape.content_pad_y,
                                    bottom: shape.content_pad_y,
                                })
                                .show(ui, |ui| {
                                    self.warp_banner(ui);
                                    self.content(ui);
                                });
                        })
                    })
                    .inner;
                if (out.state.offset.y - self.last_scroll_y).abs() > 0.2 {
                    self.last_wheel_at = Instant::now();
                }
                self.last_scroll_y = out.state.offset.y;
            });

        // Запоминаем переходы, чтобы боковые кнопки мыши работали как в браузере.
        if self.screen != self.history[self.history_pos] {
            self.history.truncate(self.history_pos + 1);
            self.history.push(self.screen);
            self.history_pos = self.history.len() - 1;
        }

        self.track_window(ctx);

        // Экран диагностики - единственный потребитель CPU/RAM/процессов.
        let watch = self.screen == Screen::Services;
        if watch != self.watching_metrics {
            self.watching_metrics = watch;
            self.handle.send(Command::WatchMetrics(watch));
        }

        self.draw_toast(ctx);
        // Отдельного «тика» интерфейса нет: движок присылает снимок и сам
        // просит перерисовку, а анимации (спиннер, тост) - каждая своя.
        // Раньше здесь был request_repaint_after(500 мс), из-за которого
        // открытое окно рисовалось вхолостую даже без изменений.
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
        self.handle.send(Command::SaveUiLayout {
            nav_collapsed: self.cfg.ui.nav_collapsed,
            nav_width: self.cfg.ui.nav_width,
            window_width: self.cfg.ui.window_width,
            window_height: self.cfg.ui.window_height,
            window_maximized: self.cfg.ui.window_maximized,
        });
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
    crate::platform::winapi::hide_window_by_title("BLOKIROVKA");
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    schedule_trim();
}

/// Через мгновение после скрытия отдаёт рабочие страницы процесса системе.
///
/// У egui+OpenGL почти вся память - куча драйвера видеокарты (на NVIDIA это
/// ~70 МБ даже у пустого окна). В фоне эти страницы не нужны: `EmptyWorkingSet`
/// отправляет их в файл подкачки, в диспетчере задач остаётся несколько
/// мегабайт. Перед вызовом проверяем, что окно всё ещё скрыто: если
/// пользователь успел открыть его снова, страницы только что понадобились бы
/// обратно и первый кадр подвис бы на подкачке.
fn schedule_trim() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(350));
        if !crate::platform::winapi::window_visible_by_title("BLOKIROVKA") {
            crate::platform::winapi::trim_memory();
        }
    });
}

fn spawn_hotkeys(handle: Handle, initial: HotkeysConfig, ui_ctx: egui::Context) -> HotkeysHandle {
    let action_handle = handle;
    let wake_ctx = ui_ctx;
    crate::platform::hotkeys::spawn(initial, move |action| match action {
        HotkeyAction::ToggleWindow => {
            if crate::platform::winapi::window_visible_by_title("BLOKIROVKA") {
                crate::platform::winapi::hide_window_by_title("BLOKIROVKA");
            } else {
                crate::platform::winapi::show_window_by_title("BLOKIROVKA");
                wake_ctx.request_repaint();
            }
        }
        HotkeyAction::ToggleAuto => {
            let snap = action_handle.snapshot();
            action_handle.send(Command::SetAuto(!snap.auto));
            wake_ctx.request_repaint();
        }
        HotkeyAction::ToggleVpn => {
            let snap = action_handle.snapshot();
            action_handle.send(Command::SetVpn(!snap.want_vpn));
            wake_ctx.request_repaint();
        }
        HotkeyAction::ToggleDpi => {
            let snap = action_handle.snapshot();
            action_handle.send(Command::SetDpi(!snap.want_dpi));
            wake_ctx.request_repaint();
        }
        HotkeyAction::ToggleTg => {
            let snap = action_handle.snapshot();
            action_handle.send(Command::SetTg(!snap.want_tg));
            wake_ctx.request_repaint();
        }
        HotkeyAction::FixInternet => {
            action_handle.send(Command::RepairInternet);
            wake_ctx.request_repaint();
        }
    })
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
                std::thread::sleep(Duration::from_millis(1000));
                crate::platform::sysproxy::clear();
                crate::platform::sysproxy::clear_split_dns();
                std::process::exit(0);
            }
        },
    );
}

fn tray_state(snap: &Snapshot) -> TrayState {
    let sub_error = [snap.vpn.state, snap.dpi.state, snap.tg.state]
        .iter()
        .any(|s| *s == crate::core::runtime::SubState::Error);
    let net_down = !snap.online && snap.cause.is_some();
    TrayState {
        auto: snap.auto,
        vpn: snap.want_vpn,
        dpi: snap.want_dpi,
        tg: snap.want_tg,
        health: if net_down || sub_error { 2 } else { 0 },
    }
}

#[derive(Clone, Copy)]
enum Caption {
    Minimize,
    Maximize,
    Close,
}

/// Кнопки заголовка: одинаковые 46×32, скруглённая подложка при наведении,
/// красный ховер у «закрыть». Минимизация рисуется линией по центру: глиф
/// шрифта в Segoe Fluent сидит ниже середины и выглядел съехавшим вниз.
fn window_button(ui: &mut egui::Ui, kind: Caption, maximized: bool) -> bool {
    let h = crate::theme::shape().title_h.min(38.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(44.0, h), egui::Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let is_close = matches!(kind, Caption::Close);
    if hovered || pressed {
        let bg = if is_close {
            egui::Color32::from_rgb(0xC4, 0x2B, 0x1C)
        } else if pressed {
            crate::theme::overlay(28)
        } else {
            crate::theme::overlay(18)
        };
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::ZERO,
            bg,
        );
    }
    let color = if hovered && is_close {
        egui::Color32::WHITE
    } else {
        crate::theme::text_dim()
    };
    // Глифы рисуем линиями: у системного шрифта квадрат «развернуть» заметно
    // крупнее тире и крестика, из-за чего кнопки выглядели разного размера.
    let painter = ui.painter();
    let c = rect.center();
    let stroke = egui::Stroke::new(1.2_f32, color);
    match kind {
        Caption::Minimize => {
            let y = c.y.round() + 0.5;
            painter.line_segment(
                [egui::pos2(c.x - 5.0, y), egui::pos2(c.x + 5.0, y)],
                stroke,
            );
        }
        Caption::Maximize if maximized => {
            // «Восстановить»: два наложенных квадрата, передний перекрывает задний.
            let size = 7.5;
            let back = egui::Rect::from_min_size(
                egui::pos2(c.x - 2.5, c.y - 5.0),
                egui::vec2(size, size),
            );
            let front = egui::Rect::from_min_size(
                egui::pos2(c.x - 5.0, c.y - 2.5),
                egui::vec2(size, size),
            );
            painter.rect(
                back,
                1.0,
                egui::Color32::TRANSPARENT,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.rect(
                front,
                1.0,
                crate::theme::bg(),
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        Caption::Maximize => {
            let square = egui::Rect::from_center_size(c, egui::vec2(10.0, 10.0));
            painter.rect(
                square,
                1.0,
                egui::Color32::TRANSPARENT,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        Caption::Close => {
            let icon_rect = egui::Rect::from_center_size(c, egui::vec2(13.0, 13.0));
            crate::ui::widgets::draw_icon(painter, icon_rect, crate::ui::widgets::Icon::Close, color);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Копирует список движка в конфиг интерфейса, только если тот изменился:
/// на каждый кадр аллокаций нет.
fn sync_list(dst: &mut Vec<String>, src: &[String]) {
    if dst.as_slice() != src {
        *dst = src.to_vec();
    }
}
