/* Hallmark · pre-emit critique: P5 H5 E4 S5 R5 V4
 * genre: editorial · macrostructure: bedside clock
 * tone: austere · anchor: brass on warm black
 * audience: someone about to sleep · use: start the fade · tone: soft, quiet
 */

//! Fenêtre GPUI (rendu Direct3D 11 / DirectWrite).
//! Le temps restant est le seul élément grand.
//! Le laiton n'apparaît que sur l'action principale et le focus.

use crate::atv::{self, PairEvent, PairSession, PowerNotice};
use crate::config::{AppConfig, CloseBehavior, MinimizeBehavior};
use crate::fade::{self, FadeCurve};
use crate::google_tv::{self, CastDevice};
use crate::logo::Logo;
use crate::mark;
use crate::pair_keys;
use crate::pair_page::PairPage;
use crate::power::SleepAction;
use crate::session::{Phase, Session};
use crate::update;
use crate::waves;
use chrono::{Local, Timelike};
use gpui::{
    bounds, canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, quad,
    rgb, rgba, size, transparent_black, AnyElement, App, Application, BorderStyle, Bounds,
    ClipboardItem, Context, Corners, CursorStyle, Edges, FocusHandle, Hsla, KeyDownEvent,
    MouseButton, PathBuilder, Render, RenderImage, Rgba, ScrollDelta, ScrollWheelEvent,
    SharedString, TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PAPER_HEX: u32 = 0x161412;
const SURFACE_HEX: u32 = 0x36302A;
const SURFACE_HOVER_HEX: u32 = 0x484038;
const WELL_HEX: u32 = 0x0C0B0A;
const INK_HEX: u32 = 0xECE6DC;
const INK_DIM_HEX: u32 = 0xB0A698;
const BRASS_HEX: u32 = 0xC49A5C;
const BRASS_HOVER_HEX: u32 = 0xD2AC70;
const ON_BRASS_HEX: u32 = 0x161412;
const ERROR_ACCENT_HEX: u32 = 0xD47660;

#[cfg(test)]
const DUSK: [u8; 3] = [196, 142, 102];
#[cfg(test)]
const SUN: [u8; 3] = [214, 168, 110];
#[cfg(test)]
const GLOW: [u8; 3] = [208, 150, 128];

const PRESETS: [u64; 5] = [15, 30, 45, 60, 90];

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveField {
    Minutes,
    Late,
    Ip,
}

#[derive(Clone, Copy)]
enum TvJob {
    On,
    Off,
    Learn,
}

struct TvReply {
    mac: String,
    notice: Option<Result<PowerNotice, String>>,
}

struct Tray {
    icon: tray_icon::TrayIcon,
    extend: tray_icon::menu::MenuItem,
    cancel: tray_icon::menu::MenuItem,
    open_id: tray_icon::menu::MenuId,
    extend_id: tray_icon::menu::MenuId,
    cancel_id: tray_icon::menu::MenuId,
    quit_id: tray_icon::menu::MenuId,
    tip: String,
}

pub fn run() -> anyhow::Result<()> {
    Application::new().run(|cx: &mut App| {
        let win_bounds = Bounds::centered(None, size(px(440.0), px(680.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(win_bounds)),
            window_min_size: Some(size(px(380.0), px(520.0))),
            titlebar: Some(TitlebarOptions {
                title: Some(SharedString::from("Nemuru")),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            focus: true,
            show: true,
            ..Default::default()
        };

        let opened = cx.open_window(options, |window, cx| {
            let hwnd = extract_hwnd(window);
            let view = cx.new(|cx| SleepApp::new(window, cx, hwnd));

            let view_for_close = view.clone();
            window.on_window_should_close(cx, move |_window, cx| {
                view_for_close.update(cx, |app, cx| app.handle_close_request(cx))
            });

            view
        });

        if let Err(err) = opened {
            log::error!("fenêtre GPUI : {err}");
            cx.quit();
        }
    });
    Ok(())
}

struct SleepApp {
    focus_handle: FocusHandle,
    hwnd: Option<isize>,
    started_at: Instant,
    last_tick: Instant,
    last_muted_poll: Instant,
    displayed_minutes: f32,
    logo_progress: f32,
    logo_hovered: bool,
    logo_frame: Option<Arc<RenderImage>>,
    logo_prev_frame: Option<Arc<RenderImage>>,
    logo: Option<Logo>,
    session: Session,
    minutes: String,
    late: String,
    curve: FadeCurve,
    action: SleepAction,
    tv_enabled: bool,
    ip: String,
    mac: String,
    learn_tried: bool,
    port: u16,
    tv_job: Option<TvJob>,
    tv_rx: Option<Receiver<TvReply>>,
    startup: bool,
    minimize_behavior: MinimizeBehavior,
    close_behavior: CloseBehavior,
    close_confirm_open: bool,
    status: String,
    error: String,
    devices: Vec<CastDevice>,
    searching: bool,
    discover_rx: Option<Receiver<Result<Vec<CastDevice>, String>>>,
    discover_open: bool,
    discover_note: String,
    about_open: bool,
    menu_open: bool,
    active_field: Option<ActiveField>,
    field_replace: bool,
    tray: Option<Tray>,
    window_shown: bool,
    tucked: bool,
    update_rx: Option<Receiver<update::Ready>>,
    pending_update: Option<update::Ready>,
    update_note: String,
    tv_paired: bool,
    pairing: Option<PairSession>,
    pair_page: Option<PairPage>,
    pair_code: String,
    pair_listening: bool,
    pair_url_copied: bool,
    held_code: Option<String>,
}

impl SleepApp {
    fn new(window: &mut Window, cx: &mut Context<Self>, hwnd: Option<isize>) -> Self {
        let mut config = AppConfig::load_or_default().unwrap_or_default();
        config.run_at_startup = crate::startup::is_enabled();

        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle);

        let tray = Tray::install()
            .map_err(|err| log::warn!("barre des tâches : {err}"))
            .ok();

        let now = Instant::now();
        let initial_minutes = config.duration_minutes as f32;

        // Boucle d'animation et de sondage (30 i/s visible, 5 i/s rangé en barre des tâches).
        cx.spawn(async move |this, cx| loop {
            let sleep_ms = this
                .read_with(cx, |app, _| {
                    if app.window_shown || app.pairing.is_some() || app.pair_page.is_some() {
                        33
                    } else if app.session.is_active() {
                        200
                    } else {
                        500
                    }
                })
                .unwrap_or(500);

            cx.background_executor()
                .timer(Duration::from_millis(sleep_ms))
                .await;

            let keep_going = this.update(cx, |app, cx| {
                app.tick(cx);
                cx.notify();
            });
            if keep_going.is_err() {
                break;
            }
        })
        .detach();

        Self {
            focus_handle,
            hwnd,
            started_at: now,
            last_tick: now,
            last_muted_poll: now,
            displayed_minutes: initial_minutes,
            logo_progress: preview_progress().unwrap_or(1.0),
            logo_hovered: false,
            logo_frame: None,
            logo_prev_frame: None,
            logo: Logo::load(),
            session: Session::new(),
            minutes: config.duration_minutes.to_string(),
            late: config.late_fade_minutes.to_string(),
            curve: config.fade_curve,
            action: config.sleep_action,
            tv_enabled: config.google_tv_enabled,
            ip: config.google_tv_ip,
            mac: config.google_tv_mac,
            learn_tried: false,
            port: config.google_tv_port,
            tv_job: None,
            tv_rx: None,
            startup: config.run_at_startup,
            minimize_behavior: config.minimize_behavior,
            close_behavior: config.close_behavior,
            close_confirm_open: false,
            status: String::new(),
            error: String::new(),
            devices: Vec::new(),
            searching: false,
            discover_rx: None,
            discover_open: false,
            discover_note: String::new(),
            about_open: false,
            menu_open: false,
            active_field: None,
            field_replace: false,
            tray,
            window_shown: true,
            tucked: false,
            update_rx: if cfg!(debug_assertions) {
                None
            } else {
                Some(update::check_in_background())
            },
            pending_update: None,
            update_note: String::new(),
            tv_paired: atv::is_paired(),
            pairing: None,
            pair_page: None,
            pair_code: String::new(),
            pair_listening: false,
            pair_url_copied: false,
            held_code: None,
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32().min(0.1);
        self.last_tick = now;

        self.session.poll();
        if self.session.view().phase == Phase::Muted
            && self.last_muted_poll.elapsed() >= Duration::from_secs(1)
        {
            self.last_muted_poll = now;
            self.session.poll_muted_audio();
        }
        self.poll_discover();
        self.poll_pairing();
        self.poll_tv();
        self.poll_update();
        self.poll_tray(cx);
        self.sync_tray();

        // Transition douce de l'horloge quand la durée change.
        if let Some(target_mins) = self.parsed_minutes() {
            let alpha = 1.0 - (-dt * 12.0).exp();
            self.displayed_minutes += (target_mins as f32 - self.displayed_minutes) * alpha;
            if (target_mins as f32 - self.displayed_minutes).abs() < 0.05 {
                self.displayed_minutes = target_mins as f32;
            }
        }

        // Transition douce du remplissage du logo.
        let view = self.session.view();
        let target_progress = match view.phase {
            Phase::Running | Phase::Finishing if !view.total.is_zero() => {
                (1.0 - view.remaining.as_secs_f32() / view.total.as_secs_f32()).clamp(0.0, 1.0)
            }
            _ => preview_progress().unwrap_or(1.0),
        };
        let p_alpha = 1.0 - (-dt * 6.0).exp();
        self.logo_progress += (target_progress - self.logo_progress) * p_alpha;

        // Met à jour la texture GPU du logo si la fenêtre est visible.
        if self.window_shown {
            if let Some(logo) = &self.logo {
                let elapsed = self.started_at.elapsed().as_secs_f32();
                let hover = if self.logo_hovered { 1.0 } else { 0.0 };
                let next_frame = logo.render_image(elapsed, self.logo_progress, hover);
                self.logo_prev_frame = self.logo_frame.replace(next_frame);
            }
        }

        // Réduire en barre des tâches si l'utilisateur a minimisé la fenêtre.
        if self.window_shown && self.minimize_behavior == MinimizeBehavior::Tray && self.tray.is_some()
        {
            if let Some(hwnd) = self.hwnd {
                if win32_is_iconic(hwnd) {
                    self.hide_window();
                }
            }
        }

        // Rangement automatique dans la zone de notification au lancement du compte.
        let active = self.session.is_active();
        if active && !self.tucked && self.tray.is_some() && self.window_shown {
            self.tucked = true;
            self.hide_window();
        } else if !active && self.tucked {
            self.tucked = false;
            if !self.window_shown {
                self.show_window();
            }
        }
    }

    fn hide_window(&mut self) {
        self.window_shown = false;
        if let Some(hwnd) = self.hwnd {
            win32_show_window(hwnd, false);
        }
    }

    fn show_window(&mut self) {
        if let Some(hwnd) = self.hwnd {
            win32_show_window(hwnd, true);
        }
        self.window_shown = true;
    }

    fn handle_close_request(&mut self, cx: &mut Context<Self>) -> bool {
        match self.close_behavior {
            CloseBehavior::Ask => {
                if !self.window_shown {
                    self.show_window();
                }
                self.menu_open = false;
                self.close_confirm_open = true;
                cx.notify();
                false
            }
            CloseBehavior::Tray => {
                if self.tray.is_some() {
                    self.hide_window();
                    cx.notify();
                    false
                } else {
                    self.quit(cx);
                    true
                }
            }
            CloseBehavior::Quit => {
                self.quit(cx);
                true
            }
        }
    }

    fn quit(&mut self, cx: &mut Context<Self>) {
        self.persist();
        self.session.shutdown();
        cx.quit();
    }

    fn parsed_minutes(&self) -> Option<u64> {
        let minutes: u64 = self.minutes.trim().parse().ok()?;
        (1..=480).contains(&minutes).then_some(minutes)
    }

    fn parsed_late(&self) -> Option<u64> {
        let late: u64 = self.late.trim().parse().ok()?;
        (1..=480).contains(&late).then_some(late)
    }

    fn nudge_minutes(&mut self, delta: i64) {
        let base = self.parsed_minutes().unwrap_or(45) as i64;
        let next = (base + delta).clamp(1, 480) as u64;
        self.minutes = next.to_string();
        self.field_replace = false;
        self.error.clear();
        self.persist();
    }

    fn nudge_late(&mut self, delta: i64) {
        let max_late = self.parsed_minutes().unwrap_or(45);
        let base = self.parsed_late().unwrap_or(10) as i64;
        let next = (base + delta).clamp(1, max_late as i64) as u64;
        self.late = next.to_string();
        self.field_replace = false;
        self.error.clear();
        self.persist();
    }

    fn config_from_form(&self) -> AppConfig {
        let duration_minutes = self.parsed_minutes().unwrap_or(45);
        let late = self
            .late
            .trim()
            .parse::<u64>()
            .unwrap_or(10)
            .clamp(1, duration_minutes);
        AppConfig {
            duration_minutes,
            fade_curve: self.curve,
            sleep_action: self.action,
            google_tv_enabled: self.tv_enabled,
            google_tv_ip: self.ip.trim().to_string(),
            google_tv_port: self.port,
            google_tv_mac: self.mac.clone(),
            late_fade_minutes: late,
            run_at_startup: self.startup,
            minimize_behavior: self.minimize_behavior,
            close_behavior: self.close_behavior,
        }
    }

    fn persist(&mut self) {
        if let Err(err) = self.config_from_form().save() {
            self.error = format!("Réglage non enregistré ({err}).");
        }
    }

    fn begin_search(&mut self) {
        if self.searching {
            return;
        }
        self.searching = true;
        self.devices.clear();
        self.error.clear();
        self.discover_note.clear();
        let (tx, rx) = mpsc::channel();
        self.discover_rx = Some(rx);
        std::thread::Builder::new()
            .name("recherche-tv".into())
            .spawn(move || {
                let result =
                    google_tv::discover(Duration::from_secs(3)).map_err(|err| err.to_string());
                let _ = tx.send(result);
            })
            .ok();
    }

    fn poll_discover(&mut self) {
        let ready = self.discover_rx.as_ref().map(|rx| rx.try_recv());
        match ready {
            Some(Ok(Ok(list))) => {
                self.discover_rx = None;
                self.searching = false;
                self.devices = one_per_name(list);
                self.discover_note = if self.devices.is_empty() {
                    "Aucune Google TV trouvée sur ce réseau.".into()
                } else {
                    String::new()
                };
            }
            Some(Ok(Err(err))) => {
                self.discover_rx = None;
                self.searching = false;
                self.discover_note = format!("Recherche impossible ({err}).");
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.discover_rx = None;
                self.searching = false;
            }
            _ => {}
        }
    }

    fn begin_tv(&mut self, job: TvJob) {
        if self.tv_rx.is_some() {
            return;
        }
        let ip = self.ip.trim().to_string();
        if ip.is_empty() {
            self.error = "Indiquez l'adresse de la télé.".into();
            return;
        }
        let mac = self.mac.clone();
        let (tx, rx) = mpsc::channel();
        self.tv_job = Some(job);
        self.tv_rx = Some(rx);
        self.error.clear();
        self.status.clear();
        std::thread::Builder::new()
            .name("télé".into())
            .spawn(move || {
                let learned = atv::hardware_address(&ip).unwrap_or(mac.clone());
                let notice = match job {
                    TvJob::Learn => None,
                    TvJob::Off => Some(
                        atv::power_off(&ip)
                            .map(|()| PowerNotice::Sleeping)
                            .map_err(|err| err.to_string()),
                    ),
                    TvJob::On => Some(atv::power_on(&ip, &learned).map_err(|err| err.to_string())),
                };
                let _ = tx.send(TvReply {
                    mac: learned,
                    notice,
                });
            })
            .ok();
    }

    fn poll_tv(&mut self) {
        if self.tv_rx.is_none()
            && !self.learn_tried
            && self.mac.is_empty()
            && self.ip.parse::<std::net::Ipv4Addr>().is_ok()
        {
            self.learn_tried = true;
            self.begin_tv(TvJob::Learn);
        }
        let ready = self.tv_rx.as_ref().map(|rx| rx.try_recv());
        let Some(ready) = ready else {
            return;
        };
        match ready {
            Ok(reply) => {
                self.tv_rx = None;
                self.tv_job = None;
                if !reply.mac.is_empty() && reply.mac != self.mac {
                    self.mac = reply.mac;
                    self.persist();
                }
                if let Some(notice) = reply.notice {
                    match notice {
                        Ok(PowerNotice::Waking) => {
                            self.error.clear();
                            self.status = "La télé s'allume.".into();
                        }
                        Ok(PowerNotice::AlreadyOn) => {
                            self.error.clear();
                            self.status = "La télé est déjà allumée.".into();
                        }
                        Ok(PowerNotice::WakePacket) => {
                            self.error.clear();
                            self.status = "Signal de réveil envoyé.".into();
                        }
                        Ok(PowerNotice::Sleeping) => {
                            self.error.clear();
                            self.status = "La télé s'éteint.".into();
                        }
                        Err(err) => {
                            self.status.clear();
                            self.error = err;
                        }
                    }
                }
            }
            Err(TryRecvError::Disconnected) => {
                self.tv_rx = None;
                self.tv_job = None;
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    fn stop_pairing_keys(&mut self) {
        if self.pair_listening {
            pair_keys::disarm();
            self.pair_listening = false;
        }
    }

    fn end_pairing(&mut self) {
        self.stop_pairing_keys();
        self.pairing = None;
        self.pair_page = None;
        self.held_code = None;
        self.pair_code.clear();
        self.pair_url_copied = false;
    }

    fn take_phone_code(&mut self) {
        let Some(code) = self.pair_page.as_ref().and_then(|page| page.poll_code()) else {
            return;
        };
        self.pair_code = code.clone();
        if let Some(session) = &self.pairing {
            let _ = session.key_sender().send(code);
        } else {
            self.held_code = Some(code);
        }
    }

    fn start_handshake(&mut self) {
        if self.pairing.is_some() {
            return;
        }
        match atv::start_pairing(&self.ip) {
            Ok(session) => {
                if let Some(code) = self.held_code.take() {
                    let _ = session.key_sender().send(code);
                }
                self.pairing = Some(session);
                self.error.clear();
            }
            Err(err) => self.error = err.to_string(),
        }
    }

    fn poll_pairing(&mut self) {
        self.take_phone_code();
        if self.pairing.is_none() {
            self.stop_pairing_keys();
            return;
        }
        let event = self.pairing.as_ref().and_then(|session| session.poll());
        match event {
            Some(PairEvent::WaitingForCode) => {
                if !self.pair_listening {
                    let sender = self.pairing.as_ref().map(|session| session.key_sender());
                    if let Some(sender) = sender {
                        if !pair_keys::arm(sender) {
                            self.error =
                                "La saisie du code sans voir la fenêtre est impossible.".into();
                        }
                    }
                    self.pair_listening = true;
                }
            }
            Some(PairEvent::Paired) => {
                self.end_pairing();
                self.tv_paired = true;
                self.error.clear();
                self.status = "La télé est appairée.".into();
            }
            Some(PairEvent::Failed(err)) => {
                self.end_pairing();
                self.error = err;
            }
            None => {}
        }
        if self.pair_listening {
            let typed = pair_keys::snapshot();
            if !typed.is_empty() {
                self.pair_code = typed;
            }
        }
    }

    fn poll_update(&mut self) {
        if let Some(rx) = &self.update_rx {
            match rx.try_recv() {
                Ok(ready) => {
                    self.pending_update = Some(ready);
                    self.update_rx = None;
                }
                Err(TryRecvError::Disconnected) => self.update_rx = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        let Some(ready) = self.pending_update.take() else {
            return;
        };
        if self.session.view().phase != Phase::Idle {
            self.pending_update = Some(ready);
            return;
        }
        if self.update_note.is_empty() {
            self.update_note = format!("Mise à jour {}.", ready.version);
            self.pending_update = Some(ready);
            return;
        }
        self.persist();
        self.session.shutdown();
        if let Err(err) = update::install(&ready) {
            self.update_note.clear();
            self.error = format!("Mise à jour impossible ({err}).");
            return;
        }
        std::process::exit(0);
    }

    fn poll_tray(&mut self, cx: &mut Context<Self>) {
        let Some(tray) = &self.tray else {
            return;
        };
        let open_id = tray.open_id.clone();
        let extend_id = tray.extend_id.clone();
        let cancel_id = tray.cancel_id.clone();
        let quit_id = tray.quit_id.clone();
        let mut open = false;
        let mut extend = false;
        let mut cancel = false;
        let mut quit = false;
        while let Ok(event) = tray_icon::menu::MenuEvent::receiver().try_recv() {
            if event.id == open_id {
                open = true;
            } else if event.id == extend_id {
                extend = true;
            } else if event.id == cancel_id {
                cancel = true;
            } else if event.id == quit_id {
                quit = true;
            }
        }
        while let Ok(event) = tray_icon::TrayIconEvent::receiver().try_recv() {
            match event {
                tray_icon::TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                }
                | tray_icon::TrayIconEvent::DoubleClick {
                    button: tray_icon::MouseButton::Left,
                    ..
                } => {
                    open = true;
                }
                _ => {}
            }
        }
        if open {
            if !self.session.is_active() {
                self.tucked = false;
            }
            self.show_window();
        }
        if extend {
            self.session.adjust_seconds(10 * 60);
        }
        if cancel {
            self.session.cancel();
        }
        if quit {
            self.quit(cx);
        }
    }

    fn sync_tray(&mut self) {
        let Some(tray) = &mut self.tray else {
            return;
        };
        let view = self.session.view();
        let tip = match view.phase {
            Phase::Running | Phase::Finishing => format!("Nemuru {}", format_clock(view.remaining)),
            _ => "Nemuru".into(),
        };
        if tray.tip != tip {
            let _ = tray.icon.set_tooltip(Some(&tip));
            tray.tip = tip;
        }
        let can_control = view.cancellable && !self.session.cancel_requested();
        tray.extend
            .set_enabled(can_control && view.phase == Phase::Running);
        tray.cancel.set_enabled(can_control);
    }

    fn try_start(&mut self) {
        let Some(minutes) = self.parsed_minutes() else {
            self.error = "Indiquez une durée entre 1 et 480 minutes.".into();
            return;
        };
        self.minutes = minutes.to_string();
        if self.tv_enabled {
            let ip = self.ip.trim();
            if ip.is_empty() {
                self.error =
                    "Indiquez l'adresse de la télé, ou laissez l'extinction décochée.".into();
                return;
            }
            if ip.parse::<std::net::Ipv4Addr>().is_err()
                && ip.parse::<std::net::Ipv6Addr>().is_err()
            {
                self.error = "Cette adresse est invalide.".into();
                return;
            }
        }
        self.active_field = None;
        self.menu_open = false;
        self.error.clear();
        self.status.clear();
        let config = self.config_from_form();
        if let Err(err) = config.save() {
            self.error = format!("Réglage non enregistré ({err}).");
        }
        self.session.start(config);
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;

        if key == "escape" {
            if self.menu_open {
                self.menu_open = false;
            } else if self.close_confirm_open {
                self.close_confirm_open = false;
            } else if self.about_open {
                self.about_open = false;
            } else if self.discover_open {
                self.discover_open = false;
            } else if self.pair_page.is_some() || self.pairing.is_some() {
                self.end_pairing();
            } else if self.active_field.is_some() {
                self.active_field = None;
                self.persist();
            } else if self.session.is_active() {
                self.session.cancel();
            }
            cx.notify();
            return;
        }

        // Si un champ texte est actif, on gère la saisie (y compris AZERTY et copier-coller).
        if let Some(field) = self.active_field {
            match key {
                "enter" => {
                    self.active_field = None;
                    self.persist();
                    cx.notify();
                    return;
                }
                "tab" => {
                    self.persist();
                    self.active_field = match field {
                        ActiveField::Minutes => {
                            if self.curve == FadeCurve::LateFade {
                                Some(ActiveField::Late)
                            } else if self.tv_enabled {
                                Some(ActiveField::Ip)
                            } else {
                                None
                            }
                        }
                        ActiveField::Late => {
                            if self.tv_enabled {
                                Some(ActiveField::Ip)
                            } else {
                                None
                            }
                        }
                        ActiveField::Ip => None,
                    };
                    cx.notify();
                    return;
                }
                "backspace" => {
                    self.field_replace = false;
                    match field {
                        ActiveField::Minutes => {
                            self.minutes.pop();
                            self.error.clear();
                        }
                        ActiveField::Late => {
                            self.late.pop();
                        }
                        ActiveField::Ip => {
                            self.ip.pop();
                            self.error.clear();
                            self.mac.clear();
                            self.learn_tried = false;
                        }
                    }
                    cx.notify();
                    return;
                }
                "up" => {
                    match field {
                        ActiveField::Minutes => {
                            let step = if mods.shift { 1 } else { 5 };
                            self.nudge_minutes(step);
                        }
                        ActiveField::Late => {
                            let step = if mods.shift { 5 } else { 1 };
                            self.nudge_late(step);
                        }
                        ActiveField::Ip => {}
                    }
                    cx.notify();
                    return;
                }
                "down" => {
                    match field {
                        ActiveField::Minutes => {
                            let step = if mods.shift { 1 } else { 5 };
                            self.nudge_minutes(-step);
                        }
                        ActiveField::Late => {
                            let step = if mods.shift { 5 } else { 1 };
                            self.nudge_late(-step);
                        }
                        ActiveField::Ip => {}
                    }
                    cx.notify();
                    return;
                }
                "v" if mods.control => {
                    if let Some(item) = cx.read_from_clipboard() {
                        if let Some(text) = item.text() {
                            match field {
                                ActiveField::Minutes => {
                                    if self.field_replace {
                                        self.minutes.clear();
                                        self.field_replace = false;
                                    }
                                    self.minutes.push_str(&text);
                                    keep_digits(&mut self.minutes);
                                    self.error.clear();
                                    self.persist();
                                }
                                ActiveField::Late => {
                                    if self.field_replace {
                                        self.late.clear();
                                        self.field_replace = false;
                                    }
                                    self.late.push_str(&text);
                                    keep_digits(&mut self.late);
                                    self.persist();
                                }
                                ActiveField::Ip => {
                                    if self.field_replace {
                                        self.ip.clear();
                                        self.field_replace = false;
                                    }
                                    self.ip.push_str(text.trim());
                                    self.error.clear();
                                    self.mac.clear();
                                    self.learn_tried = false;
                                    self.persist();
                                }
                            }
                            cx.notify();
                        }
                    }
                    return;
                }
                _ => {
                    if !mods.control && !mods.alt {
                        let typed = event
                            .keystroke
                            .key_char
                            .as_deref()
                            .unwrap_or(if key.chars().count() == 1 { key } else { "" });
                        if !typed.is_empty() {
                            match field {
                                ActiveField::Minutes => {
                                    for ch in typed.chars() {
                                        type_duration_digit(
                                            &mut self.minutes,
                                            &mut self.field_replace,
                                            ch,
                                        );
                                    }
                                    keep_digits(&mut self.minutes);
                                    self.error.clear();
                                    if self.parsed_minutes().is_some() {
                                        self.persist();
                                    }
                                }
                                ActiveField::Late => {
                                    for ch in typed.chars() {
                                        type_duration_digit(
                                            &mut self.late,
                                            &mut self.field_replace,
                                            ch,
                                        );
                                    }
                                    keep_digits(&mut self.late);
                                    self.persist();
                                }
                                ActiveField::Ip => {
                                    for ch in typed.chars() {
                                        if ch.is_ascii_hexdigit() || ch == '.' || ch == ':' {
                                            if self.field_replace {
                                                self.ip.clear();
                                                self.field_replace = false;
                                            }
                                            if self.ip.len() < 45 {
                                                self.ip.push(ch);
                                            }
                                        }
                                    }
                                    self.error.clear();
                                    self.mac.clear();
                                    self.learn_tried = false;
                                }
                            }
                            cx.notify();
                        }
                    }
                    return;
                }
            }
        }

        // Hors champ texte : Entrée lance le compte quand aucune modale n'est ouverte.
        let modal_open = self.menu_open
            || self.close_confirm_open
            || self.about_open
            || self.discover_open
            || self.pair_page.is_some()
            || self.pairing.is_some();
        if !modal_open
            && !self.session.is_active()
            && self.session.view().phase == Phase::Idle
            && key == "enter"
        {
            self.try_start();
            cx.notify();
        }
    }

    fn render_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let logo_frame = self.logo_frame.clone();
        let prev_frame = self.logo_prev_frame.take();
        let logo_aspect = self.logo.as_ref().map(|l| l.aspect()).unwrap_or(0.24);
        let logo_w = 230.0_f32;
        let logo_h = logo_w * logo_aspect;

        let logo_el: AnyElement = if let Some(frame) = logo_frame {
            div()
                .id("logo-btn")
                .cursor(CursorStyle::PointingHand)
                .w(px(logo_w))
                .h(px(logo_h))
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    this.logo_hovered = *hovered;
                    cx.notify();
                }))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.menu_open = !this.menu_open;
                    this.active_field = None;
                    cx.notify();
                }))
                .child(
                    canvas(
                        move |bounds, _, _| bounds,
                        move |bounds, _, window, _| {
                            if let Some(old) = &prev_frame {
                                let _ = window.drop_image(old.clone());
                            }
                            let _ = window.paint_image(
                                bounds,
                                Corners::default(),
                                frame.clone(),
                                0,
                                false,
                            );
                        },
                    )
                    .size_full(),
                )
                .into_any_element()
        } else {
            div()
                .id("logo-fallback")
                .cursor(CursorStyle::PointingHand)
                .text_size(px(22.0))
                .text_color(rgb(INK_HEX))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.menu_open = !this.menu_open;
                    this.active_field = None;
                    cx.notify();
                }))
                .child("Nemuru")
                .into_any_element()
        };

        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .w_full()
            .child(logo_el)
            .child(
                div()
                    .id("menu-dots")
                    .cursor(CursorStyle::PointingHand)
                    .px(px(10.0))
                    .py(px(4.0))
                    .text_size(px(18.0))
                    .text_color(if self.menu_open {
                        rgb(INK_HEX)
                    } else {
                        rgb(INK_DIM_HEX)
                    })
                    .hover(|s| s.bg(rgb(SURFACE_HOVER_HEX)).text_color(rgb(INK_HEX)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu_open = !this.menu_open;
                        this.active_field = None;
                        cx.notify();
                    }))
                    .child("···"),
            )
            .into_any_element()
    }

    fn render_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let view = self.session.view();
        let active = matches!(view.phase, Phase::Running | Phase::Finishing);
        let muted = view.phase == Phase::Muted;

        let clock_text = if active {
            format_clock(view.remaining)
        } else if self.parsed_minutes().is_some() {
            format!("{}:00", self.displayed_minutes.round().max(1.0) as u64)
        } else {
            "--:--".into()
        };

        let minutes = self.parsed_minutes().unwrap_or(0);
        let target_line = if minutes > 0 || active {
            let end = if active {
                Local::now() + chrono::Duration::seconds(view.remaining.as_secs().max(1) as i64)
            } else {
                Local::now() + chrono::Duration::minutes(minutes as i64)
            };
            if active && self.tv_enabled {
                Some(format!(
                    "{} à {} h {:02} · Google TV",
                    self.action.when(),
                    end.hour(),
                    end.minute()
                ))
            } else {
                Some(format!(
                    "{} à {} h {:02}",
                    self.action.when(),
                    end.hour(),
                    end.minute()
                ))
            }
        } else {
            None
        };

        let mut col = div().flex().flex_col().w_full().gap(px(6.0));

        // Horloge éditoriale (Georgia serif, molette pour ajuster la durée au repos).
        let clock_div = div()
            .id("bedside-clock")
            .font_family("Georgia")
            .text_size(px(68.0))
            .line_height(px(74.0))
            .text_color(rgb(INK_HEX))
            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, _, cx| {
                if !this.session.is_active() && this.session.view().phase == Phase::Idle {
                    let dy = match event.delta {
                        ScrollDelta::Lines(pt) => pt.y,
                        ScrollDelta::Pixels(pt) => f32::from(pt.y) / 20.0,
                    };
                    if dy.abs() > 0.1 {
                        let step = if event.modifiers.shift { 1 } else { 5 };
                        this.nudge_minutes(if dy > 0.0 { step } else { -step });
                        cx.notify();
                    }
                }
            }))
            .child(clock_text);
        col = col.child(clock_div);

        if let Some(line) = target_line {
            col = col.child(div().text_size(px(20.0)).text_color(rgb(INK_HEX)).child(line));
        }

        if active {
            if let Some(percent) = view.volume_percent {
                col = col.child(render_volume_bar(percent));
            }
            if !view.total.is_zero() {
                let progress =
                    (1.0 - view.remaining.as_secs_f32() / view.total.as_secs_f32()).clamp(0.0, 1.0);
                let late_mins = self.parsed_late().unwrap_or(10);
                let late_frac = fade::late_fraction(view.total.as_secs_f32(), late_mins);
                col = col.child(
                    div()
                        .pt(px(4.0))
                        .child(render_curve_preview(self.curve, late_frac, Some(progress))),
                );
            }
            if view.phase == Phase::Running && !self.session.cancel_requested() {
                let mut adjust_row = div().flex().flex_row().flex_wrap().gap(px(8.0)).pt(px(8.0));
                if view.remaining.as_secs() > 6 * 60 {
                    adjust_row = adjust_row.child(chip_el("adj-m5", "−5 min", false).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.session.adjust_seconds(-5 * 60);
                            cx.notify();
                        }),
                    ));
                }
                adjust_row = adjust_row
                    .child(chip_el("adj-p5", "+5 min", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.session.adjust_seconds(5 * 60);
                            cx.notify();
                        },
                    )))
                    .child(chip_el("adj-p15", "+15 min", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.session.adjust_seconds(15 * 60);
                            cx.notify();
                        },
                    )));
                col = col.child(adjust_row);
            }
        } else if !muted {
            let subtitle = if self.curve == FadeCurve::LateFade && minutes > 0 {
                let late = self.parsed_late().unwrap_or(10).clamp(1, minutes);
                if late < minutes {
                    let fade_at = Local::now() + chrono::Duration::minutes((minutes - late) as i64);
                    format!(
                        "Volume stable, puis baisse à {} h {:02}.",
                        fade_at.hour(),
                        fade_at.minute()
                    )
                } else {
                    "Le son baisse dès le départ.".into()
                }
            } else {
                "Le son baisse jusqu'à cette heure.".into()
            };
            col = col.child(
                div()
                    .text_size(px(14.0))
                    .text_color(rgb(INK_DIM_HEX))
                    .child(subtitle),
            );
        }

        if !view.notice.is_empty() {
            col = col.child(render_banner(
                "notice-banner",
                &view.notice,
                false,
                None::<fn(&gpui::ClickEvent, &mut Window, &mut App)>,
            ));
        }
        if !self.status.is_empty() && !active {
            let text = self.status.clone();
            col = col.child(render_banner(
                "status-banner",
                &text,
                false,
                Some(cx.listener(|this, _, _, cx| {
                    this.status.clear();
                    cx.notify();
                })),
            ));
        }
        if !self.error.is_empty() && !active {
            let text = self.error.clone();
            col = col.child(render_banner(
                "error-banner",
                &text,
                true,
                Some(cx.listener(|this, _, _, cx| {
                    this.error.clear();
                    cx.notify();
                })),
            ));
        }
        if !self.update_note.is_empty() && !active {
            col = col.child(
                div()
                    .text_size(px(14.0))
                    .text_color(rgb(INK_DIM_HEX))
                    .child(self.update_note.clone()),
            );
        }

        if !active {
            col = col.child(self.render_settings(cx));
        }

        col.into_any_element()
    }

    fn render_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let current_minutes = self.parsed_minutes();
        let mut duration_row = div().flex().flex_row().flex_wrap().items_center().gap(px(6.0));
        for m in PRESETS {
            let selected = current_minutes == Some(m);
            duration_row = duration_row.child(
                chip_el(format!("preset-{m}"), &m.to_string(), selected).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.minutes = m.to_string();
                        this.active_field = None;
                        this.error.clear();
                        this.persist();
                        cx.notify();
                    },
                )),
            );
        }
        duration_row = duration_row
            .child(
                div().pl(px(4.0)).child(
                    render_field(
                        "field-minutes",
                        &self.minutes,
                        "45",
                        46.0,
                        true,
                        self.active_field == Some(ActiveField::Minutes),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            window.focus(&this.focus_handle);
                            this.active_field = Some(ActiveField::Minutes);
                            this.field_replace = true;
                            this.menu_open = false;
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
                ),
            )
            .child(
                div()
                    .text_size(px(14.0))
                    .text_color(rgb(INK_DIM_HEX))
                    .child("min"),
            );

        // Courbes
        let mut curve_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
        for curve in FadeCurve::ALL {
            let selected = curve == self.curve;
            curve_row = curve_row.child(
                chip_el(format!("curve-{curve:?}"), curve.label(), selected).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.curve = curve;
                        this.active_field = None;
                        this.persist();
                        cx.notify();
                    }),
                ),
            );
        }

        let preview_mins = self.parsed_minutes().unwrap_or(45);
        let preview_late = self.parsed_late().unwrap_or(10);
        let preview_frac = fade::late_fraction((preview_mins * 60) as f32, preview_late);

        // Actions de fin
        let mut action_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
        for action in SleepAction::ALL {
            let selected = action == self.action;
            action_row = action_row.child(
                chip_el(format!("action-{action:?}"), action.label(), selected).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.action = action;
                        this.active_field = None;
                        this.persist();
                        cx.notify();
                    }),
                ),
            );
        }

        let mut form = div()
            .flex()
            .flex_col()
            .w_full()
            .pt(px(14.0))
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(group_label("Durée"))
                    .child(duration_row),
            )
            .child({
                let mut curve_sec = div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(group_label("Courbe"))
                    .child(curve_row)
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(rgb(INK_DIM_HEX))
                            .child(self.curve.detail()),
                    )
                    .child(render_curve_preview(self.curve, preview_frac, None));

                if self.curve == FadeCurve::LateFade {
                    let mut late_row = div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .pt(px(4.0))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .text_color(rgb(INK_HEX))
                                .child("Pendant"),
                        )
                        .child(
                            render_field(
                                "field-late",
                                &self.late,
                                "10",
                                46.0,
                                true,
                                self.active_field == Some(ActiveField::Late),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    window.focus(&this.focus_handle);
                                    this.active_field = Some(ActiveField::Late);
                                    this.field_replace = true;
                                    this.menu_open = false;
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            div()
                                .text_size(px(14.0))
                                .text_color(rgb(INK_HEX))
                                .child("minutes"),
                        );
                    if let (Some(total_m), Some(late_m)) =
                        (self.parsed_minutes(), self.parsed_late())
                    {
                        if late_m > total_m {
                            late_row = late_row.child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(rgb(INK_DIM_HEX))
                                    .child(format!("(limité à {total_m} min)")),
                            );
                        }
                    }
                    curve_sec = curve_sec.child(late_row);
                }
                curve_sec
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(group_label("À la fin"))
                    .child(action_row)
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(rgb(INK_DIM_HEX))
                            .child(self.action.detail()),
                    ),
            );

        // Google TV
        let mut tv_sec = div().flex().flex_col().gap(px(8.0)).child(
            render_toggle("toggle-tv", self.tv_enabled, "Éteindre la Google TV").on_click(
                cx.listener(|this, _, _, cx| {
                    this.tv_enabled = !this.tv_enabled;
                    this.active_field = None;
                    this.error.clear();
                    this.persist();
                    cx.notify();
                }),
            ),
        );
        if self.tv_enabled {
            tv_sec = tv_sec.child(self.render_tv_settings(cx));
        }
        form = form.child(tv_sec);

        // Démarrage Windows
        form = form.child(
            render_toggle("toggle-startup", self.startup, "Ouvrir au démarrage de Windows")
                .on_click(cx.listener(|this, _, _, cx| {
                    let next = !this.startup;
                    match crate::startup::set_enabled(next) {
                        Ok(()) => {
                            this.startup = next;
                            this.error.clear();
                            this.persist();
                        }
                        Err(err) => {
                            this.startup = crate::startup::is_enabled();
                            this.error = format!("Démarrage automatique impossible ({err}).");
                        }
                    }
                    cx.notify();
                })),
        );

        form.into_any_element()
    }

    fn render_tv_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let search_label = if self.searching {
            "Recherche"
        } else {
            "Chercher"
        };
        let ip_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .w_full()
            .child(
                div().flex_1().child(
                    render_field(
                        "field-ip",
                        &self.ip,
                        "adresse IP",
                        160.0,
                        false,
                        self.active_field == Some(ActiveField::Ip),
                    )
                    .w_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            window.focus(&this.focus_handle);
                            this.active_field = Some(ActiveField::Ip);
                            this.field_replace = true;
                            this.menu_open = false;
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
                ),
            )
            .child(
                chip_el("tv-search", search_label, false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.active_field = None;
                        this.discover_open = true;
                        this.about_open = false;
                        this.menu_open = false;
                        this.begin_search();
                        cx.notify();
                    },
                )),
            );

        let mut col = div().flex().flex_col().gap(px(8.0)).child(ip_row);

        if self.tv_paired {
            col = col.child(
                div()
                    .text_size(px(14.0))
                    .text_color(rgb(INK_DIM_HEX))
                    .child("La télé est appairée."),
            );
        }

        let mut btn_row = div().flex().flex_row().flex_wrap().gap(px(6.0));
        if self.pairing.is_none() && self.pair_page.is_none() {
            let pair_label = if self.tv_paired {
                "Appairer à nouveau"
            } else {
                "Appairer"
            };
            btn_row = btn_row.child(chip_el("tv-pair", pair_label, false).on_click(cx.listener(
                |this, _, _, cx| {
                    this.active_field = None;
                    let ip = this.ip.trim().to_string();
                    if ip.is_empty() {
                        this.error = "Indiquez l'adresse de la télé.".into();
                    } else {
                        match PairPage::open(&ip) {
                            Ok(page) => {
                                this.pair_page = Some(page);
                                this.about_open = false;
                                this.discover_open = false;
                                this.menu_open = false;
                                this.error.clear();
                            }
                            Err(err) => {
                                this.error = format!("Page du téléphone indisponible ({err}).");
                                this.start_handshake();
                            }
                        }
                    }
                    cx.notify();
                },
            )));
        }

        let on_label = if matches!(self.tv_job, Some(TvJob::On)) {
            "Allumage"
        } else {
            "Allumer"
        };
        btn_row = btn_row.child(chip_el("tv-on", on_label, false).on_click(cx.listener(
            |this, _, _, cx| {
                this.begin_tv(TvJob::On);
                cx.notify();
            },
        )));

        if self.tv_paired {
            let off_label = if matches!(self.tv_job, Some(TvJob::Off)) {
                "Extinction"
            } else {
                "Éteindre"
            };
            btn_row = btn_row.child(chip_el("tv-off", off_label, false).on_click(cx.listener(
                |this, _, _, cx| {
                    this.begin_tv(TvJob::Off);
                    cx.notify();
                },
            )));
        }

        col.child(btn_row).into_any_element()
    }

    fn render_footer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let view = self.session.view();
        let active = matches!(view.phase, Phase::Running | Phase::Finishing);
        let muted = view.phase == Phase::Muted;
        let label = if muted {
            "Rétablir le son"
        } else if active && self.session.cancel_requested() {
            "Annulation"
        } else if active {
            "Annuler"
        } else {
            "Commencer"
        };
        let is_start = label == "Commencer";
        let brass = !active || muted;

        let mut btn = div()
            .id("primary-action")
            .cursor(CursorStyle::PointingHand)
            .w_full()
            .h(px(46.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(15.0))
            .text_color(if brass {
                rgb(ON_BRASS_HEX)
            } else {
                rgb(INK_HEX)
            });

        if is_start {
            btn = btn.bg(linear_gradient(
                90.0,
                linear_color_stop(rgb(0xC48E66), 0.0),
                linear_color_stop(rgb(0xD09680), 1.0),
            ));
        } else if brass {
            btn = btn
                .bg(rgb(BRASS_HEX))
                .hover(|s| s.bg(rgb(BRASS_HOVER_HEX)));
        } else {
            btn = btn
                .bg(rgb(SURFACE_HEX))
                .hover(|s| s.bg(rgb(SURFACE_HOVER_HEX)));
        }

        btn.on_click(cx.listener(move |this, _, _, cx| {
            if muted {
                this.session.restore_sound();
            } else if active {
                this.session.cancel();
            } else {
                this.try_start();
            }
            cx.notify();
        }))
        .child(label)
        .into_any_element()
    }

    fn render_overlays(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.menu_open {
            return Some(self.render_menu_overlay(cx));
        }
        if self.close_confirm_open {
            return Some(self.render_close_confirm_modal(cx));
        }
        if self.about_open {
            return Some(self.render_about_modal(cx));
        }
        if self.discover_open {
            return Some(self.render_discover_modal(cx));
        }
        if self.pair_page.is_some() || self.pairing.is_some() {
            return Some(self.render_pairing_modal(cx));
        }
        None
    }

    fn render_menu_overlay(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let min_tray = self.minimize_behavior == MinimizeBehavior::Tray;
        let min_taskbar = self.minimize_behavior == MinimizeBehavior::Taskbar;
        let close_ask = self.close_behavior == CloseBehavior::Ask;
        let close_tray = self.close_behavior == CloseBehavior::Tray;
        let close_quit = self.close_behavior == CloseBehavior::Quit;

        div()
            .id("menu-scrim")
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.menu_open = false;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .absolute()
                    .top(px(64.0))
                    .right(px(22.0))
                    .w(px(240.0))
                    .bg(rgb(PAPER_HEX))
                    .border_1()
                    .border_color(rgb(INK_DIM_HEX))
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(menu_item("menu-about", "À propos").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.menu_open = false;
                            this.about_open = true;
                            this.discover_open = false;
                            cx.notify();
                        },
                    )))
                    .child(menu_item("menu-github", "GitHub").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.menu_open = false;
                            open_github();
                            cx.notify();
                        },
                    )))
                    .child(div().h(px(1.0)).w_full().bg(rgb(SURFACE_HEX)))
                    .child(menu_section_label("Bouton Réduire"))
                    .child(
                        menu_option("menu-min-tray", "Envoyer en barre des tâches", min_tray)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.minimize_behavior = MinimizeBehavior::Tray;
                                this.persist();
                                cx.notify();
                            })),
                    )
                    .child(
                        menu_option("menu-min-taskbar", "Réduire normalement", min_taskbar)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.minimize_behavior = MinimizeBehavior::Taskbar;
                                this.persist();
                                cx.notify();
                            })),
                    )
                    .child(div().h(px(1.0)).w_full().bg(rgb(SURFACE_HEX)))
                    .child(menu_section_label("Bouton Fermer"))
                    .child(
                        menu_option("menu-close-ask", "Demander confirmation", close_ask).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.close_behavior = CloseBehavior::Ask;
                                this.persist();
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        menu_option("menu-close-tray", "Envoyer en barre des tâches", close_tray)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close_behavior = CloseBehavior::Tray;
                                this.persist();
                                cx.notify();
                            })),
                    )
                    .child(
                        menu_option("menu-close-quit", "Quitter directement", close_quit).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.close_behavior = CloseBehavior::Quit;
                                this.persist();
                                cx.notify();
                            }),
                        ),
                    )
                    .child(div().h(px(1.0)).w_full().bg(rgb(SURFACE_HEX)))
                    .child(menu_item("menu-quit", "Quitter").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.menu_open = false;
                            this.quit(cx);
                        },
                    ))),
            )
            .into_any_element()
    }

    fn render_close_confirm_modal(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let active = self.session.is_active();
        let message = if active {
            "Un compte est en cours. Quitter annulera l'extinction et rétablira le volume."
        } else {
            "Voulez-vous quitter Nemuru ou l'envoyer dans la barre des tâches ?"
        };

        let mut buttons = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0))
            .pt(px(12.0))
            .child(
                chip_el("confirm-quit", "Quitter", true).on_click(cx.listener(|this, _, _, cx| {
                    this.close_confirm_open = false;
                    this.quit(cx);
                })),
            );

        if self.tray.is_some() {
            buttons = buttons.child(
                chip_el("confirm-tray", "Barre des tâches", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.close_confirm_open = false;
                        this.hide_window();
                        cx.notify();
                    },
                )),
            );
        }

        buttons = buttons.child(chip_el("confirm-cancel", "Annuler", false).on_click(
            cx.listener(|this, _, _, cx| {
                this.close_confirm_open = false;
                cx.notify();
            }),
        ));

        let card = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(20.0))
                    .text_color(rgb(INK_HEX))
                    .child("Fermer Nemuru ?"),
            )
            .child(
                div()
                    .pt(px(2.0))
                    .text_size(px(14.0))
                    .text_color(rgb(INK_DIM_HEX))
                    .child(message),
            )
            .child(buttons);

        modal_shell(
            "close-confirm-scrim",
            card.into_any_element(),
            Some(cx.listener(|this, _, _, cx| {
                this.close_confirm_open = false;
                cx.notify();
            })),
        )
    }

    fn render_about_modal(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let card = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(20.0))
                    .text_color(rgb(INK_HEX))
                    .child("Nemuru"),
            )
            .child(
                div()
                    .text_size(px(14.0))
                    .text_color(rgb(INK_DIM_HEX))
                    .child(format!("Version {} · GPUI", env!("CARGO_PKG_VERSION"))),
            )
            .child(
                div()
                    .pt(px(4.0))
                    .text_size(px(14.0))
                    .text_color(rgb(INK_HEX))
                    .child("Le volume baisse, puis l'ordinateur se met en veille."),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .pt(px(12.0))
                    .child(chip_el("about-gh", "GitHub", false).on_click(|_, _, _| {
                        open_github();
                    }))
                    .child(chip_el("about-close", "Fermer", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.about_open = false;
                            cx.notify();
                        },
                    ))),
            );

        modal_shell(
            "about-scrim",
            card.into_any_element(),
            Some(cx.listener(|this, _, _, cx| {
                this.about_open = false;
                cx.notify();
            })),
        )
    }

    fn render_discover_modal(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let searching = self.searching;
        let note = self.discover_note.clone();
        let devices = self.devices.clone();
        let current_ip = self.ip.clone();
        let time = self.started_at.elapsed().as_secs_f32();

        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(20.0))
                    .text_color(rgb(INK_HEX))
                    .child("Sur le réseau"),
            )
            .child(
                div()
                    .text_size(px(14.0))
                    .text_color(rgb(INK_DIM_HEX))
                    .child("Les télés qui répondent ici."),
            );

        if searching {
            card = card.child(render_searching_dots(time));
        } else if !note.is_empty() {
            card = card.child(
                div()
                    .text_size(px(14.0))
                    .text_color(rgb(INK_HEX))
                    .child(note),
            );
        }

        if !devices.is_empty() {
            let mut list = div()
                .id("discover-list")
                .flex()
                .flex_col()
                .gap(px(4.0))
                .max_h(px(220.0))
                .overflow_y_scroll();
            for (idx, device) in devices.into_iter().enumerate() {
                let selected = current_ip == device.ip;
                let dev_clone = device.clone();
                list = list.child(
                    div()
                        .id(SharedString::from(format!("dev-{idx}")))
                        .cursor(CursorStyle::PointingHand)
                        .w_full()
                        .h(px(40.0))
                        .px(px(12.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .bg(if selected {
                            rgb(INK_HEX)
                        } else {
                            rgb(SURFACE_HEX)
                        })
                        .hover(|s| {
                            if selected {
                                s
                            } else {
                                s.bg(rgb(SURFACE_HOVER_HEX))
                            }
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.mac.clear();
                            this.learn_tried = false;
                            this.ip = dev_clone.ip.clone();
                            this.port = dev_clone.port;
                            this.persist();
                            this.discover_open = false;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .text_color(if selected {
                                    rgb(PAPER_HEX)
                                } else {
                                    rgb(INK_HEX)
                                })
                                .child(device.name),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(if selected {
                                    rgb(SURFACE_HEX)
                                } else {
                                    rgb(INK_DIM_HEX)
                                })
                                .child(device.ip),
                        ),
                );
            }
            card = card.child(list);
        }

        let mut footer = div().flex().flex_row().gap(px(8.0)).pt(px(10.0));
        if !searching {
            footer = footer.child(chip_el("disc-retry", "Relancer", false).on_click(cx.listener(
                |this, _, _, cx| {
                    this.begin_search();
                    cx.notify();
                },
            )));
        }
        footer = footer.child(chip_el("disc-close", "Fermer", false).on_click(cx.listener(
            |this, _, _, cx| {
                this.discover_open = false;
                cx.notify();
            },
        )));
        card = card.child(footer);

        modal_shell(
            "discover-scrim",
            card.into_any_element(),
            Some(cx.listener(|this, _, _, cx| {
                this.discover_open = false;
                cx.notify();
            })),
        )
    }

    fn render_pairing_modal(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let waiting = self.pairing.is_some();
        let url = self.pair_page.as_ref().map(|page| page.url().to_string());
        let matrix = self
            .pair_page
            .as_ref()
            .map(|page| (page.modules().to_vec(), page.width()));
        let code = self.pair_code.clone();
        let copied = self.pair_url_copied;

        let mut card = div().flex().flex_col().gap(px(8.0)).child(
            div()
                .text_size(px(20.0))
                .text_color(rgb(INK_HEX))
                .child("Appairage"),
        );

        if !waiting {
            card = card
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(rgb(INK_HEX))
                        .child("Scannez ce code avec le téléphone, pendant que l'ordinateur est encore à l'écran."),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgb(INK_DIM_HEX))
                        .child("La page est servie par Nemuru, sur ce réseau. Le code de la télé n'en sort pas."),
                );
            if let Some((modules, width)) = matrix {
                card = card.child(div().pt(px(4.0)).child(render_qr(modules, width)));
                if let Some(url_str) = url {
                    let link_label = if copied {
                        format!("{url_str} · copié")
                    } else {
                        url_str.clone()
                    };
                    card = card.child(
                        div()
                            .id("pair-url")
                            .cursor(CursorStyle::PointingHand)
                            .text_size(px(12.0))
                            .text_color(if copied {
                                rgb(INK_HEX)
                            } else {
                                rgb(INK_DIM_HEX)
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(url_str.clone()));
                                this.pair_url_copied = true;
                                cx.notify();
                            }))
                            .child(link_label),
                    );
                }
                card = card.child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgb(INK_DIM_HEX))
                        .child("Si la page ne s'ouvre pas, autorisez Nemuru sur le réseau privé."),
                );
            }
        } else {
            card = card
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(rgb(INK_HEX))
                        .child("La télé quitte l'image de l'ordinateur et montre un code."),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgb(INK_DIM_HEX))
                        .child("Saisissez-le sur le téléphone, ou tapez-le au clavier."),
                )
                .child(
                    div()
                        .pt(px(8.0))
                        .font_family("Georgia")
                        .text_size(px(34.0))
                        .text_color(rgb(INK_HEX))
                        .child(pairing_slots(&code)),
                );
        }

        let mut footer = div().flex().flex_row().flex_wrap().gap(px(8.0)).pt(px(12.0));
        if !waiting {
            footer = footer.child(
                chip_el("pair-show", "Afficher le code sur la télé", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.start_handshake();
                        cx.notify();
                    },
                )),
            );
        }
        footer = footer.child(chip_el("pair-close", "Fermer", false).on_click(cx.listener(
            |this, _, _, cx| {
                this.end_pairing();
                cx.notify();
            },
        )));
        card = card.child(footer);

        // Un clic à côté n'interrompt jamais un appairage en cours.
        modal_shell(
            "pair-scrim",
            card.into_any_element(),
            None::<fn(&gpui::MouseDownEvent, &mut Window, &mut App)>,
        )
    }
}

impl Render for SleepApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wave_time = self.started_at.elapsed().as_secs_f32() * 0.35;

        let mut root = div()
            .id("nemuru-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus_handle);
                    if this.active_field.is_some() {
                        this.active_field = None;
                        this.persist();
                        cx.notify();
                    }
                }),
            )
            .relative()
            .size_full()
            .bg(rgb(PAPER_HEX))
            .font_family("Segoe UI")
            .text_color(rgb(INK_HEX))
            // Fond animé GPU (trame de points sur plis de soie).
            .child(
                div().absolute().inset_0().child(
                    canvas(
                        move |bounds, _, _| bounds,
                        move |bounds, _, window, _| {
                            waves::paint(window, bounds, wave_time);
                        },
                    )
                    .size_full(),
                ),
            )
            // Contenu principal : en-tête + formulaire défilant + bouton Commencer épinglé.
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .px(px(22.0))
                    .pt(px(18.0))
                    .pb(px(20.0))
                    .child(self.render_header(cx))
                    .child(
                        div()
                            .id("body-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .pt(px(10.0))
                            .pb(px(12.0))
                            .child(self.render_body(cx)),
                    )
                    .child(div().pt(px(10.0)).child(self.render_footer(cx))),
            );

        if let Some(overlay) = self.render_overlays(cx) {
            root = root.child(overlay);
        }

        root
    }
}

fn group_label(text: &'static str) -> impl IntoElement {
    div()
        .text_size(px(14.0))
        .text_color(rgb(INK_HEX))
        .child(text)
}

fn chip_el(id: impl Into<SharedString>, label: &str, selected: bool) -> gpui::Stateful<gpui::Div> {
    let label = label.to_owned();
    let mut el = div()
        .id(id.into())
        .cursor(CursorStyle::PointingHand)
        .px(px(12.0))
        .h(px(34.0))
        .min_w(px(36.0))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.0));
    if selected {
        el = el.bg(rgb(INK_HEX)).text_color(rgb(PAPER_HEX));
    } else {
        el = el
            .bg(rgb(SURFACE_HEX))
            .text_color(rgb(INK_HEX))
            .hover(|s| s.bg(rgb(SURFACE_HOVER_HEX)));
    }
    el.child(label)
}

fn render_field(
    id: &'static str,
    value: &str,
    hint: &str,
    width: f32,
    centered: bool,
    focused: bool,
) -> gpui::Stateful<gpui::Div> {
    let display = if value.is_empty() {
        hint.to_owned()
    } else if focused {
        format!("{value}|")
    } else {
        value.to_owned()
    };
    let text_color = if value.is_empty() {
        rgb(INK_DIM_HEX)
    } else {
        rgb(INK_HEX)
    };
    let mut el = div()
        .id(id)
        .cursor(CursorStyle::IBeam)
        .w(px(width))
        .h(px(34.0))
        .px(px(8.0))
        .bg(rgb(WELL_HEX))
        .border_b_2()
        .border_color(if focused {
            rgb(BRASS_HEX)
        } else {
            rgb(SURFACE_HOVER_HEX)
        })
        .flex()
        .items_center()
        .text_size(px(14.0))
        .text_color(text_color);
    if centered {
        el = el.justify_center();
    }
    el.child(display)
}

fn render_toggle(id: &'static str, on: bool, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .py(px(2.0))
        .child(
            div()
                .w(px(16.0))
                .h(px(16.0))
                .bg(rgb(SURFACE_HEX))
                .flex()
                .items_center()
                .justify_center()
                .child(if on {
                    div().w(px(16.0)).h(px(16.0)).bg(rgb(INK_HEX))
                } else {
                    div()
                }),
        )
        .child(
            div()
                .text_size(px(14.0))
                .text_color(rgb(INK_HEX))
                .child(label),
        )
}

fn menu_item(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .w_full()
        .px(px(14.0))
        .py(px(9.0))
        .text_size(px(14.0))
        .text_color(rgb(INK_HEX))
        .hover(|s| s.bg(rgb(SURFACE_HOVER_HEX)))
        .child(label)
}

fn menu_section_label(label: &'static str) -> impl IntoElement {
    div()
        .w_full()
        .px(px(14.0))
        .pt(px(8.0))
        .pb(px(3.0))
        .text_size(px(12.0))
        .text_color(rgb(INK_DIM_HEX))
        .child(label)
}

fn menu_option(
    id: &'static str,
    label: &'static str,
    selected: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .w_full()
        .px(px(14.0))
        .py(px(7.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .text_size(px(13.0))
        .text_color(if selected {
            rgb(INK_HEX)
        } else {
            rgb(INK_DIM_HEX)
        })
        .hover(|s| s.bg(rgb(SURFACE_HOVER_HEX)).text_color(rgb(INK_HEX)))
        .child(
            div()
                .w(px(6.0))
                .h(px(6.0))
                .rounded(px(3.0))
                .bg(if selected {
                    rgb(BRASS_HEX)
                } else {
                    rgb(SURFACE_HEX)
                }),
        )
        .child(label)
}

fn render_banner(
    id: &'static str,
    text: &str,
    is_error: bool,
    on_dismiss: Option<impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static>,
) -> AnyElement {
    let accent = if is_error {
        rgb(ERROR_ACCENT_HEX)
    } else {
        rgb(BRASS_HEX)
    };
    let mut row = div()
        .w_full()
        .bg(rgb(WELL_HEX))
        .border_l_4()
        .border_color(accent)
        .px(px(10.0))
        .py(px(8.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .flex_1()
                .text_size(px(13.0))
                .text_color(rgb(INK_HEX))
                .child(text.to_owned()),
        );
    if let Some(dismiss) = on_dismiss {
        row = row.child(
            div()
                .id(id)
                .cursor(CursorStyle::PointingHand)
                .px(px(6.0))
                .text_size(px(15.0))
                .text_color(rgb(INK_DIM_HEX))
                .hover(|s| s.text_color(rgb(INK_HEX)))
                .on_click(dismiss)
                .child("×"),
        );
    }
    row.into_any_element()
}

fn render_volume_bar(percent: u8) -> AnyElement {
    let frac = (percent as f32 / 100.0).clamp(0.0, 1.0);
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .w_full()
        .child(
            div()
                .text_size(px(14.0))
                .text_color(rgb(INK_HEX))
                .child(format!("Volume {percent} %")),
        )
        .child(
            div()
                .flex_1()
                .h(px(6.0))
                .bg(rgb(SURFACE_HEX))
                .child(
                    canvas(
                        move |b, _, _| b,
                        move |b, _, window, _| {
                            let w = f32::from(b.size.width) * frac;
                            if w > 0.5 {
                                window.paint_quad(fill(
                                    bounds(b.origin, size(px(w), b.size.height)),
                                    rgb(INK_HEX),
                                ));
                            }
                        },
                    )
                    .size_full(),
                ),
        )
        .into_any_element()
}

/// Courbe de baisse du volume peinte en GPU (`PathBuilder` + `paint_path`).
fn render_curve_preview(
    curve: FadeCurve,
    late_fraction: f32,
    progress: Option<f32>,
) -> AnyElement {
    div()
        .w_full()
        .h(px(44.0))
        .bg(rgb(WELL_HEX))
        .border_1()
        .border_color(rgb(SURFACE_HEX))
        .child(
            canvas(
                move |b, _, _| b,
                move |b, _, window, _| {
                    let pad_x = 10.0_f32;
                    let pad_y = 7.0_f32;
                    let left = f32::from(b.origin.x) + pad_x;
                    let top = f32::from(b.origin.y) + pad_y;
                    let w = (f32::from(b.size.width) - pad_x * 2.0).max(2.0);
                    let h = (f32::from(b.size.height) - pad_y * 2.0).max(2.0);
                    let bottom = top + h;

                    const SAMPLES: usize = 48;
                    let mut pts = Vec::with_capacity(SAMPLES + 1);
                    for i in 0..=SAMPLES {
                        let t = i as f32 / SAMPLES as f32;
                        let f = fade::volume_factor(t, curve, late_fraction);
                        pts.push(point(px(left + t * w), px(bottom - f * h)));
                    }

                    // Repère discret du début de descente pour « Sur la fin ».
                    if curve == FadeCurve::LateFade {
                        let start_t = (1.0 - late_fraction.clamp(0.02, 1.0)).clamp(0.0, 1.0);
                        if start_t > 0.02 && start_t < 0.98 {
                            let x = left + start_t * w;
                            window.paint_quad(fill(
                                bounds(point(px(x), px(top)), size(px(1.0), px(h))),
                                rgb(SURFACE_HOVER_HEX),
                            ));
                        }
                    }

                    // Nappe translucide sous la courbe.
                    let mut area = PathBuilder::fill();
                    area.move_to(point(px(left), px(bottom)));
                    for p in &pts {
                        area.line_to(*p);
                    }
                    area.line_to(point(px(left + w), px(bottom)));
                    area.close();
                    if let Ok(path) = area.build() {
                        window.paint_path(path, rgba(0xC49A5C24));
                    }

                    if let Some(p) = progress {
                        let p = p.clamp(0.0, 1.0);
                        let sx = left + p * w;
                        let sy = bottom - fade::volume_factor(p, curve, late_fraction) * h;
                        let split = point(px(sx), px(sy));

                        let mut past = PathBuilder::stroke(px(2.0));
                        past.move_to(pts[0]);
                        for pt in pts.iter().skip(1).filter(|pt| f32::from(pt.x) < sx) {
                            past.line_to(*pt);
                        }
                        past.line_to(split);
                        if let Ok(path) = past.build() {
                            window.paint_path(path, rgb(BRASS_HEX));
                        }

                        let mut future = PathBuilder::stroke(px(1.5));
                        future.move_to(split);
                        for pt in pts.iter().filter(|pt| f32::from(pt.x) > sx) {
                            future.line_to(*pt);
                        }
                        if let Ok(path) = future.build() {
                            window.paint_path(path, rgb(INK_DIM_HEX));
                        }

                        let r = 3.5_f32;
                        window.paint_quad(quad(
                            bounds(point(px(sx - r), px(sy - r)), size(px(r * 2.0), px(r * 2.0))),
                            Corners::all(px(r)),
                            rgb(BRASS_HEX),
                            Edges::default(),
                            transparent_black(),
                            BorderStyle::Solid,
                        ));
                    } else {
                        let mut line = PathBuilder::stroke(px(1.75));
                        line.move_to(pts[0]);
                        for pt in pts.iter().skip(1) {
                            line.line_to(*pt);
                        }
                        if let Ok(path) = line.build() {
                            window.paint_path(path, rgb(INK_HEX));
                        }
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}

fn render_searching_dots(time: f32) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(
            div().w(px(36.0)).h(px(20.0)).child(
                canvas(
                    move |b, _, _| b,
                    move |b, _, window, _| {
                        let cy = f32::from(b.origin.y) + f32::from(b.size.height) * 0.5;
                        for index in 0..3 {
                            let phase = time * 3.2 - index as f32 * 0.7;
                            let glow = 0.5 + 0.5 * phase.sin();
                            let r = 2.5 + glow * 1.5;
                            let cx = f32::from(b.origin.x) + 5.0 + index as f32 * 12.0;
                            let color = blend_hex(SURFACE_HOVER_HEX, INK_HEX, glow);
                            window.paint_quad(quad(
                                bounds(
                                    point(px(cx - r), px(cy - r)),
                                    size(px(r * 2.0), px(r * 2.0)),
                                ),
                                Corners::all(px(r)),
                                color,
                                Edges::default(),
                                transparent_black(),
                                BorderStyle::Solid,
                            ));
                        }
                    },
                )
                .size_full(),
            ),
        )
        .child(
            div()
                .text_size(px(14.0))
                .text_color(rgb(INK_DIM_HEX))
                .child("Recherche"),
        )
        .into_any_element()
}

fn render_qr(modules: Vec<bool>, width: usize) -> AnyElement {
    let quiet = 2usize;
    let cells = width + quiet * 2;
    let scale = (210.0 / cells.max(1) as f32).floor().max(3.0);
    let side = cells as f32 * scale;
    div()
        .w(px(side))
        .h(px(side))
        .child(
            canvas(
                move |b, _, _| b,
                move |b, _, window, _| {
                    window.paint_quad(fill(b, rgb(INK_HEX)));
                    let ox = f32::from(b.origin.x) + quiet as f32 * scale;
                    let oy = f32::from(b.origin.y) + quiet as f32 * scale;
                    for y in 0..width {
                        for x in 0..width {
                            if modules.get(y * width + x).copied().unwrap_or(false) {
                                window.paint_quad(fill(
                                    bounds(
                                        point(px(ox + x as f32 * scale), px(oy + y as f32 * scale)),
                                        size(px(scale), px(scale)),
                                    ),
                                    rgb(PAPER_HEX),
                                ));
                            }
                        }
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}

fn modal_shell(
    id: &'static str,
    content: AnyElement,
    on_scrim: Option<impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static>,
) -> AnyElement {
    let mut scrim = div()
        .id(id)
        .absolute()
        .inset_0()
        .bg(rgba(0x000000A0))
        .flex()
        .items_center()
        .justify_center()
        .px(px(28.0));
    if let Some(handler) = on_scrim {
        scrim = scrim.on_mouse_down(MouseButton::Left, handler);
    }
    scrim
        .child(
            div()
                .w_full()
                .max_w(px(360.0))
                .bg(rgb(PAPER_HEX))
                .border_1()
                .border_color(rgb(INK_DIM_HEX))
                .p(px(22.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(content),
        )
        .into_any_element()
}

fn blend_hex(from: u32, to: u32, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    let unpack = |hex: u32| {
        [
            ((hex >> 16) & 0xFF) as f32,
            ((hex >> 8) & 0xFF) as f32,
            (hex & 0xFF) as f32,
        ]
    };
    let a = unpack(from);
    let b = unpack(to);
    Rgba {
        r: (a[0] + (b[0] - a[0]) * t) / 255.0,
        g: (a[1] + (b[1] - a[1]) * t) / 255.0,
        b: (a[2] + (b[2] - a[2]) * t) / 255.0,
        a: 1.0,
    }
    .into()
}

impl Tray {
    fn install() -> anyhow::Result<Self> {
        use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
        let _ = MenuEvent::receiver();
        let menu = Menu::new();
        let open_id = MenuId::new("open");
        let extend_id = MenuId::new("extend");
        let cancel_id = MenuId::new("cancel");
        let quit_id = MenuId::new("quit");
        let open = MenuItem::with_id(open_id.clone(), "Ouvrir", true, None);
        let extend = MenuItem::with_id(extend_id.clone(), "+10 min", false, None);
        let cancel = MenuItem::with_id(cancel_id.clone(), "Annuler", false, None);
        let quit = MenuItem::with_id(quit_id.clone(), "Quitter", true, None);
        menu.append(&open)?;
        menu.append(&extend)?;
        menu.append(&cancel)?;
        menu.append(&quit)?;
        let rgba_bytes = mark::rgba(32);
        let icon = tray_icon::Icon::from_rgba(rgba_bytes, 32, 32)?;
        let tray_icon = tray_icon::TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Nemuru")
            .with_icon(icon)
            .build()?;

        Ok(Self {
            icon: tray_icon,
            extend,
            cancel,
            open_id,
            extend_id,
            cancel_id,
            quit_id,
            tip: "Nemuru".into(),
        })
    }
}

fn extract_hwnd(window: &Window) -> Option<isize> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}

fn win32_is_iconic(hwnd_raw: isize) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::IsIconic;
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
        IsIconic(hwnd).as_bool()
    }
}

fn win32_show_window(hwnd_raw: isize, show: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, IsIconic, SetForegroundWindow, ShowWindow, SW_HIDE, SW_RESTORE, SW_SHOW,
    };
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
        if show {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
        } else {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

fn keep_digits(text: &mut String) {
    let next: String = text.chars().filter_map(duration_digit).take(3).collect();
    if next != *text {
        *text = next;
    }
}

fn type_duration_digit(value: &mut String, replace: &mut bool, ch: char) {
    if let Some(digit) = duration_digit(ch) {
        if *replace {
            value.clear();
            *replace = false;
        }
        if value.len() < 3 {
            value.push(digit);
        }
    }
}

fn duration_digit(ch: char) -> Option<char> {
    match ch {
        '0'..='9' => Some(ch),
        '&' => Some('1'),
        'é' | 'É' => Some('2'),
        '"' => Some('3'),
        '\'' => Some('4'),
        '(' => Some('5'),
        '-' | '−' => Some('6'),
        'è' | 'È' => Some('7'),
        '_' => Some('8'),
        'ç' | 'Ç' => Some('9'),
        'à' | 'À' => Some('0'),
        _ => None,
    }
}

/// Un appareil répond souvent en IPv4 et en IPv6. On garde une ligne par nom,
/// l'adresse IPv4 en priorité, plus facile à lire et à recopier.
fn one_per_name(list: Vec<CastDevice>) -> Vec<CastDevice> {
    let has_v4 = |name: &str| {
        list.iter()
            .any(|device| device.name == name && device.ip.parse::<std::net::Ipv4Addr>().is_ok())
    };
    let mut kept: Vec<CastDevice> = Vec::new();
    for device in &list {
        let v4 = device.ip.parse::<std::net::Ipv4Addr>().is_ok();
        if (v4 || !has_v4(&device.name))
            && !kept
                .iter()
                .any(|seen| seen.name == device.name && seen.ip == device.ip)
        {
            kept.push(device.clone());
        }
    }
    kept
}

fn open_github() {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    unsafe {
        let _ = ShellExecuteW(
            None,
            windows::core::w!("open"),
            windows::core::w!("https://github.com/t12lve/nemuru"),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

fn pairing_slots(code: &str) -> String {
    let mut slots = ['·'; 6];
    for (index, character) in code.chars().take(6).enumerate() {
        slots[index] = character;
    }
    slots
        .iter()
        .map(|slot| slot.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_clock(remaining: Duration) -> String {
    let secs = remaining.as_secs();
    format!("{}:{:02}", secs / 60, secs % 60)
}

#[cfg(debug_assertions)]
fn preview_progress() -> Option<f32> {
    std::env::var("NEMURU_APERCU").ok()?.parse().ok()
}

#[cfg(not(debug_assertions))]
fn preview_progress() -> Option<f32> {
    None
}

#[cfg(test)]
fn sunset_color(t: f32, vertical: f32, lift: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let horizontal = if t < 0.5 {
        mix_rgb(DUSK, SUN, t / 0.5)
    } else {
        mix_rgb(SUN, GLOW, (t - 0.5) / 0.5)
    };
    let shade = 0.95 + vertical.clamp(0.0, 1.0) * 0.08 + lift;
    let channel = |value: f32| (value * shade).round().clamp(0.0, 255.0) as u8;
    [
        channel(horizontal[0]),
        channel(horizontal[1]),
        channel(horizontal[2]),
    ]
}

#[cfg(test)]
fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] as f32 + (b[0] as f32 - a[0] as f32) * t,
        a[1] as f32 + (b[1] as f32 - a[1] as f32) * t,
        a[2] as f32 + (b[2] as f32 - a[2] as f32) * t,
    ]
}

#[cfg(test)]
fn contrast_ratio(background: [u8; 3], foreground: [u8; 3]) -> f32 {
    let lighter = relative_luminance(background).max(relative_luminance(foreground));
    let darker = relative_luminance(background).min(relative_luminance(foreground));
    (lighter + 0.05) / (darker + 0.05)
}

#[cfg(test)]
fn relative_luminance(color: [u8; 3]) -> f32 {
    let channel = |value: u8| {
        let s = value as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color[0]) + 0.7152 * channel(color[1]) + 0.0722 * channel(color[2])
}

#[cfg(test)]
mod devices {
    use super::one_per_name;
    use crate::google_tv::CastDevice;

    fn device(name: &str, ip: &str) -> CastDevice {
        CastDevice {
            name: name.into(),
            ip: ip.into(),
            port: 8009,
        }
    }

    #[test]
    fn keeps_one_row_per_name_and_prefers_ipv4() {
        let kept = one_per_name(vec![
            device("Chambre", "fd00::1"),
            device("Chambre", "10.0.0.19"),
            device("Gaming", "fd00::2"),
            device("Salon", "10.0.0.16"),
            device("Salon", "10.0.0.16"),
        ]);
        let ips: Vec<&str> = kept.iter().map(|d| d.ip.as_str()).collect();
        assert_eq!(ips, ["10.0.0.19", "fd00::2", "10.0.0.16"]);
    }
}

#[cfg(test)]
mod digits {
    use super::{duration_digit, keep_digits};

    #[test]
    fn azerty_number_row_becomes_digits() {
        let mapped: String = "&é\"'(-è_çà".chars().filter_map(duration_digit).collect();
        assert_eq!(mapped, "1234567890");
    }

    #[test]
    fn duration_keeps_three_digits() {
        let mut text = String::from("éèçà");
        keep_digits(&mut text);
        assert_eq!(text, "279");
    }

    #[test]
    fn digits_come_in_with_or_without_caps_lock() {
        let without_caps: String = "&é\"'(-è_çà".chars().filter_map(duration_digit).collect();
        let with_caps: String = "1234567890".chars().filter_map(duration_digit).collect();
        let with_shift: String = "ÉÈÇÀ".chars().filter_map(duration_digit).collect();
        assert_eq!(without_caps, "1234567890");
        assert_eq!(with_caps, "1234567890");
        assert_eq!(with_shift, "2790");
    }

    #[test]
    fn first_digit_replaces_the_preset_value() {
        let mut text = String::from("45");
        let mut replace = true;
        for ch in "é(".chars() {
            super::type_duration_digit(&mut text, &mut replace, ch);
        }
        assert_eq!(text, "25");
    }

    #[test]
    fn a_non_digit_keeps_the_value_selected() {
        let mut text = String::from("45");
        let mut replace = true;
        super::type_duration_digit(&mut text, &mut replace, 'a');
        assert_eq!(text, "45");
        assert!(replace);
        super::type_duration_digit(&mut text, &mut replace, '2');
        assert_eq!(text, "2");
    }

    #[test]
    fn typing_stops_at_three_digits() {
        let mut text = String::new();
        let mut replace = false;
        for ch in "1234".chars() {
            super::type_duration_digit(&mut text, &mut replace, ch);
        }
        assert_eq!(text, "123");
    }
}

#[cfg(test)]
mod sunset_contrast {
    use super::{contrast_ratio, sunset_color};

    const ON_BRASS: [u8; 3] = [22, 20, 18];

    #[test]
    fn button_text_stays_readable_across_the_sunset() {
        for step in 0..=8 {
            let t = step as f32 / 8.0;
            for vertical in [0.0, 1.0] {
                for lift in [0.0, 0.045, -0.06] {
                    let color = sunset_color(t, vertical, lift);
                    let ratio = contrast_ratio(color, ON_BRASS);
                    assert!(
                        ratio >= 4.5,
                        "t={t} vertical={vertical} lift={lift} ratio={ratio:.2} color={color:?}"
                    );
                }
            }
        }
    }
}
