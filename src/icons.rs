use gtk::glib;

#[derive(Clone, Copy)]
pub enum Icon {
    Play,
    Pause,
    Reset,
    Hourglass,
    Stopwatch,
    Close,
    Pin,
}

fn source(icon: Icon) -> &'static str {
    match icon {
        Icon::Play => include_str!("../assets/icons/play.svg"),
        Icon::Pause => include_str!("../assets/icons/pause.svg"),
        Icon::Reset => include_str!("../assets/icons/rotate-ccw.svg"),
        Icon::Hourglass => include_str!("../assets/icons/hourglass.svg"),
        Icon::Stopwatch => include_str!("../assets/icons/timer.svg"),
        Icon::Close => include_str!("../assets/icons/close.svg"),
        Icon::Pin => include_str!("../assets/icons/pin.svg"),
    }
}

pub fn paintable(icon: Icon, mono: bool) -> gtk::Svg {
    let mark = if mono { "url(#gpa:foreground) currentColor" } else { "url(#gpa:accent) #7f87df" };
    let svg = source(icon)
        .replace("var(--negen-accent, currentColor)", mark)
        .replace("stroke=\"currentColor\"", "stroke=\"url(#gpa:foreground) currentColor\"");
    gtk::Svg::from_bytes(&glib::Bytes::from_owned(svg.into_bytes()))
}

pub fn image(icon: Icon, mono: bool, size: i32) -> gtk::Image {
    let img = gtk::Image::from_paintable(Some(&paintable(icon, mono)));
    img.set_pixel_size(size);
    img
}
