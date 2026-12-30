# Reloj

A clock for Wayland with a countdown timer and a stopwatch. It lives on the
layer shell, so it floats above windows on every workspace, and it stays out
of the way until it is needed: open it from a bar module or a key, or pin it
to keep the clock on screen. Styled in the NEJEN slate blue palette, and the
timer module of NEJEN's bar.

Built with Rust, GTK 4.22 and gtk4-layer-shell. Tested on Hyprland.

## Using it

- **Open the panel**: `reloj panel`, a keybinding, or the bar module. Escape,
  the close button or a click on the clock face closes it.
- **Timer**: pick a preset, type a duration (`25m`, `90s`, `1h30m`, `10:00`)
  and press Enter, or set the time with `-1m`/`+1m` or the scroll wheel over
  the digits, then press play.
- **Stopwatch**: switch tabs and press play.
- **Pin**: the pin button keeps the clock on screen after the panel closes.
  A pinned clock shows a running timer or stopwatch under the date.
- **Move it**: drag the clock anywhere. The position is remembered.

When a timer finishes, the clock appears and pulses red, a chime plays and a
critical notification is sent. Click the clock or start another timer to stop
it; it stops by itself after a minute.

While the panel is open: Space start/pause, R reset, `+`/`-` add or remove a
minute, T and S switch tabs, Escape close.

## Commands

One clock runs per session. Every other `reloj` invocation forwards its
command to it and exits.

```
reloj                   show the clock, starting it if needed
reloj start             run in the background; the clock appears only if pinned
reloj toggle            show or hide the clock
reloj show | hide
reloj panel             open or close the timer panel
reloj pin               keep the clock on screen, or stop keeping it there
reloj timer DURATION    start a countdown: 25m, 90s, 1h30m, 10:00, 25
reloj timer +1m | -1m   add or remove time
reloj timer             start or pause the countdown
reloj timer reset
reloj stopwatch         start or pause the stopwatch
reloj stopwatch reset
reloj status            print the timer as JSON for a waybar module
reloj status --follow   keep printing a line whenever it changes
reloj quit
```

`reloj status` only reads the state the running clock publishes in
`$XDG_RUNTIME_DIR/reloj/status.toml`; it never starts the clock.

## Install

On Arch Linux, build and install the package:

```sh
git clone https://github.com/negensystems/reloj
cd reloj/packaging
makepkg -si
```

On other systems (needs `gtk4` 4.22 or newer, `gtk4-layer-shell` and cargo):

```sh
make install        # ~/.local/bin/reloj, a desktop entry and its icon
```

Start it with the session so keys and the bar reach a running clock. On
Hyprland with uwsm:

```lua
hl.on("hyprland.start", function()
    hl.exec_cmd("uwsm-app -- reloj start")
end)
hl.bind("SUPER + CTRL + T", hl.dsp.exec_cmd("reloj panel"))
```

After an update, restart it with `reloj quit && reloj start`.

## Waybar

`reloj status --follow` stays running and prints one line of JSON per change
(woken by inotify, and once a second while something is counting), so the
bar spawns nothing per second. Each line has `text`, `tooltip`, `class`
(`idle`, `running`, `paused` or `done`) and `alt` (`timer` or `stopwatch`).

```jsonc
"custom/timer": {
  "exec": "reloj status --follow",
  "return-type": "json",
  "format": "{icon} {text}",
  "format-icons": { "timer": "T", "stopwatch": "S" },
  "on-click": "reloj panel",
  "on-click-middle": "reloj timer",
  "on-click-right": "reloj timer reset",
  "on-scroll-up": "reloj timer +1m",
  "on-scroll-down": "reloj timer -1m"
}
```

## Configuration

`~/.config/reloj/config.toml` sets the clock format, the corner it is placed
from, the layer, the monitor, the timer presets and the alarm sound. See
`config.example.toml` for every key and its default.

`~/.config/reloj/style.css` is loaded on top of the built-in style
(`assets/style.css`). The built-in style reads its colors from CSS variables,
so a theme only has to set those:

```css
.reloj {
  --reloj-fg: #c7d0ff;
  --reloj-muted: #767ca0;
  --reloj-accent: #7f87df;
  --reloj-border: #4a4f8a;
  --reloj-bg: #08080a;
  --reloj-alert: #ff3030;
}
```

`style.css` may `@import` other files. Send the clock `SIGUSR1`
(`pkill -USR1 -x reloj`) to reload it without a restart; NEJEN does this on
`nejen theme set`.

## Development

```sh
cargo run -- start   # run from the source tree
make test
```

Rendering uses GTK's cairo renderer unless `GSK_RENDERER` is set: a clock
that redraws once a second gains nothing from the GPU and uses about 30 MB
less memory without it.

## License

MIT, see `LICENSE`. The icons in `assets` come from the NEGEN icon set and
keep their own copyright notice.
