use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gdk, gio, glib, graphene};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::cli::Command;
use crate::config::{self, Config, State};
use crate::hypr;
use crate::icons::{self, Icon};
use crate::status;
use crate::timer::{self, Countdown, Phase, Stopwatch, now};

const STYLE: &str = include_str!("../assets/style.css");
const DRAG_SLOP: f64 = 4.0;
const RING_SECS: u32 = 60;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Timer,
    Stopwatch,
}

struct Drag {
    margins: (i32, i32),
    cursor: Option<(f64, f64)>,
    press: (f64, f64),
    moved: bool,
}

struct Ui {
    window: gtk::ApplicationWindow,
    frame: gtk::Box,
    face: gtk::Box,
    time: gtk::Label,
    date: gtk::Label,
    mini_timer: gtk::Box,
    mini_timer_label: gtk::Label,
    mini_watch: gtk::Box,
    mini_watch_label: gtk::Label,
    panel: gtk::Box,
    tab_timer: gtk::ToggleButton,
    tab_watch: gtk::ToggleButton,
    pin: gtk::ToggleButton,
    close: gtk::Button,
    big: gtk::Label,
    bar: gtk::ProgressBar,
    timer_only: gtk::Box,
    presets: Vec<(gtk::Button, u64)>,
    entry: gtk::Entry,
    minus: gtk::Button,
    plus: gtk::Button,
    play: gtk::Button,
    play_icon: gtk::Image,
    play_svg: gtk::Svg,
    pause_svg: gtk::Svg,
    reset: gtk::Button,
}

pub struct Reloj {
    cfg: Config,
    state: RefCell<State>,
    countdown: RefCell<Countdown>,
    stopwatch: RefCell<Stopwatch>,
    mode: Cell<Mode>,
    expanded: Cell<bool>,
    hidden: Cell<bool>,
    swallow_click: Cell<bool>,
    tick: RefCell<Option<glib::SourceId>>,
    ring: RefCell<Option<glib::SourceId>>,
    drag: RefCell<Option<Drag>>,
    published: RefCell<String>,
    user_css: gtk::CssProvider,
    ui: Ui,
}

impl Reloj {
    pub fn new(app: &gtk::Application) -> Rc<Self> {
        let cfg = Config::load();
        let state = State::load();
        let user_css = load_css();
        let ui = Ui::build(app, &cfg);
        let duration = Duration::from_secs(state.timer).clamp(Duration::from_secs(1), timer::MAX);
        let this = Rc::new(Self {
            cfg,
            state: RefCell::new(state),
            countdown: RefCell::new(Countdown::new(duration)),
            stopwatch: RefCell::default(),
            mode: Cell::new(Mode::Timer),
            expanded: Cell::new(false),
            hidden: Cell::new(false),
            swallow_click: Cell::new(false),
            tick: RefCell::default(),
            ring: RefCell::default(),
            drag: RefCell::default(),
            published: RefCell::default(),
            user_css,
            ui,
        });
        this.place();
        this.connect();
        let this2 = this.clone();
        glib_unix::unix_signal_add_local(libc::SIGUSR1, move || {
            load_user_css(&this2.user_css);
            glib::ControlFlow::Continue
        });
        this.update();
        this
    }

    pub fn run(self: &Rc<Self>, cmd: Command) {
        match cmd {
            Command::Start | Command::Status { .. } => {}
            Command::Show => self.show(),
            Command::Hide => self.hide(),
            Command::Toggle => {
                if self.ui.window.is_visible() {
                    self.hide()
                } else {
                    self.show()
                }
            }
            Command::Panel => {
                if !self.expanded.get() {
                    self.hidden.set(false);
                }
                self.set_expanded(!self.expanded.get());
            }
            Command::Pin => self.set_pinned(!self.state.borrow().pinned),
            Command::Timer(Some(d)) => self.start_timer(d),
            Command::Timer(None) => {
                self.set_mode(Mode::Timer);
                self.play();
            }
            Command::TimerAdjust(secs) => {
                self.set_mode(Mode::Timer);
                self.adjust(secs);
            }
            Command::TimerReset => {
                self.set_mode(Mode::Timer);
                self.reset();
            }
            Command::Stopwatch => {
                self.set_mode(Mode::Stopwatch);
                self.play();
            }
            Command::StopwatchReset => {
                self.set_mode(Mode::Stopwatch);
                self.reset();
            }
            Command::Quit => {
                self.state.borrow().save();
                if let Some(app) = self.ui.window.application() {
                    app.quit();
                }
            }
        }
        self.update();
    }

    fn sync_visibility(&self) {
        let pinned = self.state.borrow().pinned;
        let ringing = self.ring.borrow().is_some();
        let visible = ringing || self.expanded.get() || (pinned && !self.hidden.get());
        if visible != self.ui.window.is_visible() {
            self.ui.window.set_visible(visible);
        }
    }

    fn show(self: &Rc<Self>) {
        self.hidden.set(false);
        if !self.state.borrow().pinned {
            self.set_expanded(true);
        }
    }

    fn hide(self: &Rc<Self>) {
        self.silence();
        self.hidden.set(true);
        self.set_expanded(false);
    }

    fn set_pinned(self: &Rc<Self>, on: bool) {
        {
            let mut s = self.state.borrow_mut();
            s.pinned = on;
            s.save();
        }
        if on {
            self.hidden.set(false);
        }
        self.update();
    }

    fn place(&self) {
        let (window, corner) = (&self.ui.window, self.cfg.corner);
        window.set_anchor(Edge::Top, corner.top());
        window.set_anchor(Edge::Bottom, !corner.top());
        window.set_anchor(Edge::Left, corner.left());
        window.set_anchor(Edge::Right, !corner.left());
        let s = self.state.borrow();
        window.set_margin(self.h_edge(), s.x.max(0));
        window.set_margin(self.v_edge(), s.y.max(0));
    }

    fn h_edge(&self) -> Edge {
        if self.cfg.corner.left() { Edge::Left } else { Edge::Right }
    }

    fn v_edge(&self) -> Edge {
        if self.cfg.corner.top() { Edge::Top } else { Edge::Bottom }
    }

    fn connect(self: &Rc<Self>) {
        let ui = &self.ui;

        let this = self.clone();
        ui.tab_timer.connect_toggled(move |b| {
            if b.is_active() {
                this.set_mode(Mode::Timer);
            }
        });
        let this = self.clone();
        ui.tab_watch.connect_toggled(move |b| {
            if b.is_active() {
                this.set_mode(Mode::Stopwatch);
            }
        });
        let this = self.clone();
        ui.pin.connect_toggled(move |b| {
            if b.is_active() != this.state.borrow().pinned {
                this.set_pinned(b.is_active());
            }
        });

        self.on_click(&ui.close, |r| r.set_expanded(false));
        self.on_click(&ui.play, |r| r.play());
        self.on_click(&ui.reset, |r| r.reset());
        self.on_click(&ui.minus, |r| r.adjust(-60));
        self.on_click(&ui.plus, |r| r.adjust(60));
        for (button, minutes) in &ui.presets {
            let minutes = *minutes;
            self.on_click(button, move |r| r.start_timer(Duration::from_secs(minutes * 60)));
        }

        let this = self.clone();
        ui.entry.connect_activate(move |e| match timer::parse_duration(&e.text()) {
            Some(d) => {
                e.set_text("");
                GtkWindowExt::set_focus(&this.ui.window, None::<&gtk::Widget>);
                this.start_timer(d);
            }
            None => e.add_css_class("error"),
        });
        ui.entry.connect_changed(|e| e.remove_css_class("error"));

        let scroll = gtk::EventControllerScroll::new(
            gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE,
        );
        let this = self.clone();
        scroll.connect_scroll(move |_, _, dy| {
            if this.mode.get() == Mode::Timer && dy != 0.0 {
                this.adjust(if dy < 0.0 { 60 } else { -60 });
            }
            glib::Propagation::Stop
        });
        ui.big.add_controller(scroll);

        // A press that stops the alarm does nothing else.
        let press = gtk::GestureClick::new();
        press.set_button(0);
        press.set_propagation_phase(gtk::PropagationPhase::Capture);
        let this = self.clone();
        press.connect_pressed(move |_, _, _, _| this.swallow_click.set(this.silence()));
        ui.window.add_controller(press);

        let drag = gtk::GestureDrag::new();
        let this = self.clone();
        drag.connect_drag_begin(move |_, x, y| {
            let s = this.state.borrow();
            *this.drag.borrow_mut() = Some(Drag { margins: (s.x, s.y), cursor: hypr::cursor(), press: (x, y), moved: false });
        });
        let this = self.clone();
        drag.connect_drag_update(move |g, ox, oy| this.drag_to(g, ox, oy));
        let this = self.clone();
        drag.connect_drag_end(move |_, ox, oy| {
            let Some(d) = this.drag.take() else { return };
            this.ui.frame.remove_css_class("dragging");
            let swallowed = this.swallow_click.take();
            if d.moved {
                if d.cursor.is_none() {
                    this.shift(d.margins, ox, oy);
                }
                this.state.borrow().save();
            } else if !swallowed && this.on_face(d.press) {
                this.set_expanded(!this.expanded.get());
            }
            this.update();
        });
        ui.window.add_controller(drag);

        let keys = gtk::EventControllerKey::new();
        let this = self.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            match key {
                gdk::Key::Escape if this.expanded.get() => this.set_expanded(false),
                gdk::Key::space => this.play(),
                gdk::Key::r | gdk::Key::R => this.reset(),
                gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add => this.adjust(60),
                gdk::Key::minus | gdk::Key::KP_Subtract => this.adjust(-60),
                gdk::Key::t | gdk::Key::T => this.set_mode(Mode::Timer),
                gdk::Key::s | gdk::Key::S => this.set_mode(Mode::Stopwatch),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        ui.window.add_controller(keys);

        let this = self.clone();
        ui.window.connect_close_request(move |_| {
            this.hide();
            this.update();
            glib::Propagation::Stop
        });
    }

    fn on_click(self: &Rc<Self>, button: &gtk::Button, f: impl Fn(&Rc<Self>) + 'static) {
        let this = self.clone();
        button.connect_clicked(move |_| f(&this));
    }

    fn drag_to(&self, gesture: &gtk::GestureDrag, ox: f64, oy: f64) {
        let mut slot = self.drag.borrow_mut();
        let Some(d) = slot.as_mut() else { return };
        if !d.moved {
            if ox.hypot(oy) < DRAG_SLOP {
                return;
            }
            d.moved = true;
            gesture.set_state(gtk::EventSequenceState::Claimed);
            self.ui.frame.add_css_class("dragging");
        }
        let Some(start) = d.cursor else { return };
        let Some(at) = hypr::cursor() else { return };
        let margins = d.margins;
        drop(slot);
        self.shift(margins, at.0 - start.0, at.1 - start.1);
    }

    fn shift(&self, (x, y): (i32, i32), dx: f64, dy: f64) {
        let dx = if self.cfg.corner.left() { dx } else { -dx };
        let dy = if self.cfg.corner.top() { dy } else { -dy };
        self.move_to(x + dx.round() as i32, y + dy.round() as i32);
    }

    fn move_to(&self, x: i32, y: i32) {
        let window = &self.ui.window;
        let (mut x, mut y) = (x.max(0), y.max(0));
        if let Some(g) = window.surface().and_then(|s| s.display().monitor_at_surface(&s)).map(|m| m.geometry()) {
            x = x.min((g.width() - window.width()).max(0));
            y = y.min((g.height() - window.height()).max(0));
        }
        window.set_margin(self.h_edge(), x);
        window.set_margin(self.v_edge(), y);
        let mut s = self.state.borrow_mut();
        s.x = x;
        s.y = y;
    }

    fn on_face(&self, (x, y): (f64, f64)) -> bool {
        let point = graphene::Point::new(x as f32, y as f32);
        self.ui
            .window
            .compute_point(&self.ui.face, &point)
            .is_some_and(|p| self.ui.face.contains(p.x() as f64, p.y() as f64))
    }

    // Only the open panel takes the keyboard, never an alarm.
    fn set_expanded(self: &Rc<Self>, on: bool) {
        self.expanded.set(on);
        self.ui.panel.set_visible(on);
        set_class(&self.ui.frame, "expanded", on);
        if !on {
            GtkWindowExt::set_focus(&self.ui.window, None::<&gtk::Widget>);
        }
        self.ui.window.set_keyboard_mode(if on { KeyboardMode::OnDemand } else { KeyboardMode::None });
        self.update();
    }

    fn set_mode(self: &Rc<Self>, mode: Mode) {
        if self.mode.replace(mode) == mode {
            return;
        }
        self.ui.tab_timer.set_active(mode == Mode::Timer);
        self.ui.tab_watch.set_active(mode == Mode::Stopwatch);
        self.update();
    }

    fn play(self: &Rc<Self>) {
        self.silence();
        match self.mode.get() {
            Mode::Timer => self.countdown.borrow_mut().toggle(now()),
            Mode::Stopwatch => self.stopwatch.borrow_mut().toggle(now()),
        }
        self.update();
    }

    fn reset(self: &Rc<Self>) {
        self.silence();
        match self.mode.get() {
            Mode::Timer => self.countdown.borrow_mut().reset(),
            Mode::Stopwatch => self.stopwatch.borrow_mut().reset(),
        }
        self.update();
    }

    fn adjust(self: &Rc<Self>, secs: i64) {
        if self.mode.get() != Mode::Timer {
            return;
        }
        self.silence();
        self.countdown.borrow_mut().adjust(secs, now());
        self.remember_duration();
        self.update();
    }

    fn start_timer(self: &Rc<Self>, d: Duration) {
        self.silence();
        self.set_mode(Mode::Timer);
        self.countdown.borrow_mut().start_with(d, now());
        self.remember_duration();
        self.update();
    }

    fn remember_duration(&self) {
        let secs = self.countdown.borrow().duration.as_secs();
        let mut s = self.state.borrow_mut();
        if s.timer != secs {
            s.timer = secs;
            s.save();
        }
    }

    fn ring(self: &Rc<Self>) {
        self.silence();
        self.ui.frame.add_css_class("ringing");
        let set = timer::format_countdown(self.countdown.borrow().duration);
        if self.cfg.notify {
            spawn(&["notify-send", "--app-name=Reloj", "--urgency=critical", "Time is up", &format!("The {set} timer has finished.")]);
        }
        let sound = &self.cfg.sound;
        if !sound.is_empty() && Path::new(sound).exists() && !spawn(&["pw-play", sound]) {
            spawn(&["paplay", sound]);
        }
        let this = self.clone();
        let id = glib::timeout_add_seconds_local_once(RING_SECS, move || {
            this.ring.take();
            this.stop_ringing();
            this.update();
        });
        *self.ring.borrow_mut() = Some(id);
    }

    fn silence(&self) -> bool {
        let Some(id) = self.ring.take() else { return false };
        id.remove();
        self.stop_ringing();
        true
    }

    fn stop_ringing(&self) {
        self.ui.frame.remove_css_class("ringing");
        self.countdown.borrow_mut().acknowledge();
    }

    fn update(self: &Rc<Self>) {
        let finished = self.countdown.borrow_mut().poll(now());
        if finished {
            self.ring();
        }
        self.refresh();
        self.sync_visibility();
        self.publish();
        self.schedule();
    }

    fn publish(&self) {
        let text = status::encode(&self.countdown.borrow(), &self.stopwatch.borrow());
        if *self.published.borrow() != text {
            status::publish(&text);
            *self.published.borrow_mut() = text;
        }
    }

    fn schedule(self: &Rc<Self>) {
        if let Some(id) = self.tick.take() {
            id.remove();
        }
        let this = self.clone();
        let id = glib::timeout_add_local_once(self.next_delay(), move || {
            this.tick.take();
            this.update();
        });
        *self.tick.borrow_mut() = Some(id);
    }

    fn next_delay(&self) -> Duration {
        let now = now();
        let period: u64 = if self.cfg.seconds { 1_000_000 } else { 60_000_000 };
        let wall = glib::real_time() as u64;
        let mut next = Duration::from_micros(period - wall % period);
        if let Some(d) = self.countdown.borrow().next_change(now) {
            next = next.min(d);
        }
        let sw = self.stopwatch.borrow();
        if sw.is_running() {
            let tenths = self.expanded.get() && self.mode.get() == Mode::Stopwatch;
            let step: u128 = if tenths { 100 } else { 1000 };
            let into = sw.elapsed(now).as_millis() % step;
            next = next.min(Duration::from_millis((step - into) as u64));
        }
        next + Duration::from_millis(2)
    }

    fn refresh(&self) {
        let now = now();
        let ui = &self.ui;
        if let Ok(dt) = glib::DateTime::now_local() {
            ui.time.set_markup(&self.clock_markup(&dt));
            let date = (!self.cfg.date.is_empty()).then(|| dt.format(&self.cfg.date).ok()).flatten();
            ui.date.set_visible(date.is_some());
            if let Some(d) = date {
                ui.date.set_text(&d.to_uppercase());
            }
        }

        let pinned = self.state.borrow().pinned;
        if ui.pin.is_active() != pinned {
            ui.pin.set_active(pinned);
        }
        ui.pin.set_tooltip_text(Some(if pinned { "Stop keeping the clock on screen" } else { "Keep the clock on screen" }));

        let cd = self.countdown.borrow();
        let sw = self.stopwatch.borrow();
        let expanded = self.expanded.get();
        ui.mini_timer.set_visible(!expanded && cd.is_active());
        ui.mini_timer_label.set_text(&timer::format_countdown(cd.remaining(now)));
        set_class(&ui.mini_timer, "paused", matches!(cd.phase(), Phase::Paused { .. }));
        ui.mini_watch.set_visible(!expanded && sw.is_active());
        ui.mini_watch_label.set_text(&timer::format_elapsed(sw.elapsed(now)));
        set_class(&ui.mini_watch, "paused", !sw.is_running());

        let is_timer = self.mode.get() == Mode::Timer;
        let running = if is_timer {
            ui.big.set_text(&timer::format_countdown(cd.remaining(now)));
            ui.bar.set_fraction(cd.progress(now));
            set_class(&ui.big, "paused", matches!(cd.phase(), Phase::Paused { .. }));
            matches!(cd.phase(), Phase::Running { .. })
        } else {
            ui.big.set_text(&timer::format_stopwatch(sw.elapsed(now)));
            set_class(&ui.big, "paused", sw.is_active() && !sw.is_running());
            sw.is_running()
        };
        for w in [ui.bar.upcast_ref::<gtk::Widget>(), ui.timer_only.upcast_ref(), ui.minus.upcast_ref(), ui.plus.upcast_ref()] {
            w.set_visible(is_timer);
        }
        let icon = if running { &ui.pause_svg } else { &ui.play_svg };
        if ui.play_icon.paintable().as_ref() != Some(icon.upcast_ref()) {
            ui.play_icon.set_paintable(Some(icon));
        }
        ui.play.set_tooltip_text(Some(match (running, is_timer) {
            (true, _) => "Pause",
            (false, true) if matches!(cd.phase(), Phase::Paused { .. }) => "Resume",
            (false, false) if sw.is_active() => "Resume",
            _ => "Start",
        }));
    }

    fn clock_markup(&self, dt: &glib::DateTime) -> String {
        let fmt = match (self.cfg.hour24, self.cfg.seconds) {
            (true, true) => "%H:%M:%S",
            (true, false) => "%H:%M",
            (false, true) => "%l:%M:%S",
            (false, false) => "%l:%M",
        };
        let main = dt.format(fmt).map(|s| s.trim_start().to_string()).unwrap_or_default();
        if self.cfg.hour24 {
            return main;
        }
        let ampm = dt.format("%p").map(|s| s.to_string()).unwrap_or_default();
        format!("{main}<span size=\"45%\"> {}</span>", glib::markup_escape_text(&ampm))
    }
}

impl Ui {
    fn build(app: &gtk::Application, cfg: &Config) -> Self {
        let window = gtk::ApplicationWindow::new(app);
        window.set_title(Some("Reloj"));
        window.set_resizable(false);
        window.add_css_class("reloj-window");
        window.init_layer_shell();
        window.set_namespace(Some("reloj"));
        window.set_layer(match cfg.layer {
            config::Layer::Top => Layer::Top,
            config::Layer::Overlay => Layer::Overlay,
        });
        window.set_keyboard_mode(KeyboardMode::None);
        if !cfg.monitor.is_empty() {
            match find_monitor(&cfg.monitor) {
                Some(m) => window.set_monitor(Some(&m)),
                None => eprintln!("reloj: no monitor named {}", cfg.monitor),
            }
        }

        let time = label("time");
        let date = label("date");
        let (mini_timer, mini_timer_label) = mini(Icon::Hourglass);
        let (mini_watch, mini_watch_label) = mini(Icon::Stopwatch);
        let face = vbox("face", 0);
        for w in [time.upcast_ref::<gtk::Widget>(), date.upcast_ref(), mini_timer.upcast_ref(), mini_watch.upcast_ref()] {
            face.append(w);
        }

        let tab_timer = tab(Icon::Hourglass, "Timer");
        let tab_watch = tab(Icon::Stopwatch, "Stopwatch");
        tab_watch.set_group(Some(&tab_timer));
        tab_timer.set_active(true);
        let pin = gtk::ToggleButton::builder().child(&icons::image(Icon::Pin, false, 16)).focusable(false).build();
        pin.add_css_class("square");
        pin.set_hexpand(true);
        pin.set_halign(gtk::Align::End);
        let close = icon_button(Icon::Close, "Close");
        close.add_css_class("square");
        let tabs = hbox("tabs", 4);
        for w in [tab_timer.upcast_ref::<gtk::Widget>(), tab_watch.upcast_ref(), pin.upcast_ref(), close.upcast_ref()] {
            tabs.append(w);
        }

        let big = label("big");
        let bar = gtk::ProgressBar::new();
        bar.add_css_class("bar");

        let minus = text_button("-1m", "Remove a minute");
        let plus = text_button("+1m", "Add a minute");
        let play_svg = icons::paintable(Icon::Play, false);
        let pause_svg = icons::paintable(Icon::Pause, false);
        let play_icon = gtk::Image::from_paintable(Some(&play_svg));
        play_icon.set_pixel_size(16);
        let play = gtk::Button::builder().child(&play_icon).focusable(false).build();
        play.add_css_class("primary");
        let reset = icon_button(Icon::Reset, "Reset");
        let controls = hbox("controls", 6);
        controls.set_homogeneous(true);
        for b in [&minus, &play, &reset, &plus] {
            controls.append(b);
        }

        let presets_row = hbox("presets", 6);
        presets_row.set_homogeneous(true);
        let presets = cfg
            .presets
            .iter()
            .map(|&m| {
                let b = text_button(&preset_label(m), &format!("Start a {} timer", timer::format_countdown(Duration::from_secs(m * 60))));
                presets_row.append(&b);
                (b, m)
            })
            .collect();
        let entry = gtk::Entry::builder().placeholder_text("25m, 1h30m, 10:00").css_classes(["duration"]).build();
        let timer_only = vbox("timer-only", 6);
        if !cfg.presets.is_empty() {
            timer_only.append(&presets_row);
        }
        timer_only.append(&entry);

        let panel = vbox("panel", 0);
        for w in [tabs.upcast_ref::<gtk::Widget>(), big.upcast_ref(), bar.upcast_ref(), controls.upcast_ref(), timer_only.upcast_ref()] {
            panel.append(w);
        }
        panel.set_visible(false);

        let frame = vbox("reloj", 0);
        frame.append(&face);
        frame.append(&panel);
        window.set_child(Some(&frame));

        Self {
            window,
            frame,
            face,
            time,
            date,
            mini_timer,
            mini_timer_label,
            mini_watch,
            mini_watch_label,
            panel,
            tab_timer,
            tab_watch,
            pin,
            close,
            big,
            bar,
            timer_only,
            presets,
            entry,
            minus,
            plus,
            play,
            play_icon,
            play_svg,
            pause_svg,
            reset,
        }
    }
}

fn label(class: &str) -> gtk::Label {
    gtk::Label::builder().css_classes([class]).build()
}

fn vbox(class: &str, spacing: i32) -> gtk::Box {
    gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(spacing).css_classes([class]).build()
}

fn hbox(class: &str, spacing: i32) -> gtk::Box {
    gtk::Box::builder().spacing(spacing).css_classes([class]).build()
}

fn mini(icon: Icon) -> (gtk::Box, gtk::Label) {
    let row = hbox("mini", 6);
    row.set_halign(gtk::Align::Center);
    let text = gtk::Label::new(None);
    row.append(&icons::image(icon, true, 12));
    row.append(&text);
    (row, text)
}

fn tab(icon: Icon, text: &str) -> gtk::ToggleButton {
    let content = hbox("tab-content", 6);
    content.append(&icons::image(icon, false, 14));
    content.append(&gtk::Label::new(Some(text)));
    gtk::ToggleButton::builder().child(&content).focusable(false).build()
}

fn icon_button(icon: Icon, tooltip: &str) -> gtk::Button {
    gtk::Button::builder().child(&icons::image(icon, false, 16)).tooltip_text(tooltip).focusable(false).build()
}

fn text_button(text: &str, tooltip: &str) -> gtk::Button {
    gtk::Button::builder().label(text).tooltip_text(tooltip).focusable(false).build()
}

fn preset_label(minutes: u64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h{m}"),
    }
}

fn set_class(w: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    if on { w.add_css_class(class) } else { w.remove_css_class(class) }
}

fn find_monitor(name: &str) -> Option<gdk::Monitor> {
    let monitors = gdk::Display::default()?.monitors();
    (0..monitors.n_items())
        .filter_map(|i| monitors.item(i)?.downcast::<gdk::Monitor>().ok())
        .find(|m| m.connector().as_deref() == Some(name))
}

fn load_css() -> gtk::CssProvider {
    let base = gtk::CssProvider::new();
    base.load_from_string(STYLE);
    let user = gtk::CssProvider::new();
    load_user_css(&user);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &base, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        gtk::style_context_add_provider_for_display(&display, &user, gtk::STYLE_PROVIDER_PRIORITY_USER);
    }
    user
}

fn load_user_css(provider: &gtk::CssProvider) {
    let path = config::config_dir().join("style.css");
    if path.exists() {
        provider.load_from_path(&path);
    } else {
        provider.load_from_string("");
    }
}

fn spawn(argv: &[&str]) -> bool {
    let argv: Vec<&OsStr> = argv.iter().map(OsStr::new).collect();
    gio::Subprocess::newv(&argv, gio::SubprocessFlags::STDOUT_SILENCE | gio::SubprocessFlags::STDERR_SILENCE).is_ok()
}

#[cfg(test)]
mod tests {
    use super::preset_label;

    #[test]
    fn preset_labels() {
        assert_eq!(preset_label(5), "5m");
        assert_eq!(preset_label(60), "1h");
        assert_eq!(preset_label(90), "1h30");
    }
}
