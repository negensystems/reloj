mod cli;
mod config;
mod hypr;
mod icons;
mod status;
mod timer;
mod ui;

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gio, glib};

use cli::{Command, Parsed};

const APP_ID: &str = "com.negensystems.Reloj";

fn main() -> glib::ExitCode {
    // SIGUSR1 reloads the clock's style; it must not kill `reloj status`.
    unsafe { libc::signal(libc::SIGUSR1, libc::SIG_IGN) };

    let args: Vec<String> = std::env::args().skip(1).collect();
    match cli::parse(&args) {
        Parsed::Print(text) => {
            println!("{text}");
            return glib::ExitCode::SUCCESS;
        }
        Parsed::Fail(text) => {
            eprintln!("{text}");
            return glib::ExitCode::from(2);
        }
        Parsed::Run(Command::Status { follow }) => {
            if follow {
                status::follow();
            } else {
                println!("{}", status::waybar(timer::now()));
            }
            return glib::ExitCode::SUCCESS;
        }
        Parsed::Run(_) => {}
    }

    // Uses about 30 MB less than the GPU renderer.
    if std::env::var_os("GSK_RENDERER").is_none() {
        // SAFETY: still single threaded, GTK has not started.
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }

    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    let widget: Rc<RefCell<Option<Rc<ui::Reloj>>>> = Rc::default();
    let slot = widget.clone();
    app.connect_startup(move |app| {
        *slot.borrow_mut() = Some(ui::Reloj::new(app));
    });
    app.connect_shutdown(|_| status::withdraw());
    app.connect_command_line(move |_, line| {
        let args: Vec<String> = line.arguments().iter().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
        let Parsed::Run(cmd) = cli::parse(&args) else { return glib::ExitCode::from(2) };
        if let Some(w) = widget.borrow().as_ref() {
            w.run(cmd);
        }
        glib::ExitCode::SUCCESS
    });

    app.run_with_args(&std::env::args().take(1).chain(args).collect::<Vec<_>>())
}
