//! Client `/pad ...` command registered through `Hooks::register_client_commands`:
//! provides full virtual gamepad injection, `/pad status` JSON inspection, family/connection
//! simulation, and `/pad open controller|binds|radial|device` shortcuts (replacing the old
//! engine `sunrise-ctl pad` hardwiring with pure typed mod API).
use crate::gamepad::{Button, GlyphStyle, PadState};
use crate::hardware::Connection;
use crate::settings_ui::{Tab, View};
use crate::{RUNTIME, SHARED, SharedSnapshot};
use mod_api::{ClientHost, Command, CommandArgumentValue, RegisterClientCommandsEvent, Text};
use serde_json::json;

const HELP: &[&str] = &[
    "/pad status",
    "/pad BUTTON down|up|tap",
    "/pad stick left|right X Y",
    "/pad trigger left|right VALUE",
    "/pad release",
    "/pad connection connected [FAMILY]|disconnected",
    "/pad family xbox|playstation|nintendo|auto",
    "/pad open controller|binds|radial|device",
    "/pad set KEY VALUE",
];

fn style_named(name: &str) -> Result<GlyphStyle, String> {
    GlyphStyle::ALL
        .into_iter()
        .find(|s| s.name() == name)
        .ok_or_else(|| format!("family must be xbox, playstation, nintendo or auto, not {name}"))
}

pub(crate) fn register(event: &mut RegisterClientCommandsEvent<'_>) {
    event
        .commands
        .push(Command::new("pad").executes_client(|host, _| {
            let _ = host.chat_line(Text::literal(HELP.join(" | ")));
            Some(1)
        }));
    event.commands.push(
        Command::new("pad <args:text>").executes_client(|host, inv| {
            let raw = match inv.argument("args") {
                Some(CommandArgumentValue::String(s)) => s.as_str(),
                _ => "",
            };
            let words: Vec<&str> = raw.split_whitespace().collect();
            match run_pad_command(host, &words) {
                Ok(text) => {
                    let _ = host.chat_line(Text::literal(text));
                    Some(1)
                }
                Err(err) => {
                    let _ = host.chat_line(Text::literal(
                        json!({ "ok": false, "error": err }).to_string(),
                    ));
                    Some(0)
                }
            }
        }),
    );
}

fn run_pad_command(host: &mut dyn ClientHost, words: &[&str]) -> Result<String, String> {
    let arg = |i: usize| -> Result<&str, String> {
        words
            .get(i)
            .copied()
            .ok_or_else(|| format!("usage: {}", HELP[0]))
    };
    let number = |i: usize| -> Result<f32, String> {
        let v: f32 = arg(i)?.parse().map_err(|e| format!("bad number: {e}"))?;
        if v.is_finite() {
            Ok(v)
        } else {
            Err("not a number".to_owned())
        }
    };

    match arg(0)? {
        "status" => {
            let snap = SharedSnapshot::take(host);
            let mut rt = RUNTIME
                .lock()
                .map_err(|_| "controller runtime lock poisoned".to_owned())?;
            Ok(rt.status_json(host, &snap).to_string())
        }
        "connection" => {
            let change = match arg(1)? {
                "connected" => Connection::Connected(match words.get(2) {
                    Some(family) => style_named(family)?,
                    None => GlyphStyle::PlayStation,
                }),
                "disconnected" => Connection::Disconnected { active: true },
                other => {
                    return Err(format!(
                        "connection must be connected or disconnected, not {other}"
                    ));
                }
            };
            let mut rt = RUNTIME
                .lock()
                .map_err(|_| "controller runtime lock poisoned".to_owned())?;
            rt.connections.push(change);
            Ok(json!({ "ok": true }).to_string())
        }
        "family" => {
            let style = style_named(arg(1)?)?;
            let mut sh = SHARED
                .lock()
                .map_err(|_| "controller shared lock poisoned".to_owned())?;
            sh.ensure_loaded(host);
            sh.style = style;
            Ok(json!({ "ok": true }).to_string())
        }
        "release" => {
            let mut rt = RUNTIME
                .lock()
                .map_err(|_| "controller runtime lock poisoned".to_owned())?;
            rt.menu.armed = None;
            rt.radial.menu.cancel();
            rt.menu.stop_craft();
            rt.injected = PadState::default();
            rt.taps.clear();
            Ok(json!({ "ok": true }).to_string())
        }
        "stick" => {
            let v = [number(2)?.clamp(-1.0, 1.0), number(3)?.clamp(-1.0, 1.0)];
            let mut rt = RUNTIME
                .lock()
                .map_err(|_| "controller runtime lock poisoned".to_owned())?;
            match arg(1)? {
                "left" => rt.injected.left = v,
                "right" => rt.injected.right = v,
                other => return Err(format!("stick must be left or right, not {other}")),
            }
            Ok(json!({ "ok": true }).to_string())
        }
        "trigger" => {
            let v = number(2)?.clamp(0.0, 1.0);
            let mut rt = RUNTIME
                .lock()
                .map_err(|_| "controller runtime lock poisoned".to_owned())?;
            match arg(1)? {
                "left" => rt.injected.triggers[0] = v,
                "right" => rt.injected.triggers[1] = v,
                other => return Err(format!("trigger must be left or right, not {other}")),
            }
            Ok(json!({ "ok": true }).to_string())
        }
        "open" => {
            let (view, tab) = match arg(1)? {
                "controller" | "general" => (View::Main, Tab::General),
                "binds" | "bindings" => (View::Main, Tab::Bindings),
                "device" => (View::Main, Tab::Device),
                "radial" => (View::Radial, Tab::Bindings),
                other => {
                    return Err(format!(
                        "open target must be controller, binds, radial or device, not {other}"
                    ));
                }
            };
            {
                let mut sh = SHARED
                    .lock()
                    .map_err(|_| "controller shared lock poisoned".to_owned())?;
                sh.ensure_loaded(host);
                let snap = sh.settings.clone();
                sh.ui.prepare_open(&snap, view, tab);
            }
            crate::settings_ui::open_or_rebuild(host);
            Ok(json!({ "ok": true }).to_string())
        }
        "set" => {
            let key = arg(1)?;
            let val = words[2..].join(" ");
            let key = key.strip_prefix("pad.").unwrap_or(key);
            let line = format!("{key}:{val}");
            let mut sh = SHARED
                .lock()
                .map_err(|_| "controller shared lock poisoned".to_owned())?;
            sh.ensure_loaded(host);
            let mut merged = sh.settings.serialize();
            merged.push_str(&line);
            merged.push('\n');
            sh.settings = crate::gamepad::PadSettings::parse(&merged);
            if let Some(dir) = sh.config_dir.as_ref() {
                sh.settings.save(dir);
            }
            Ok(json!({ "ok": true }).to_string())
        }
        name => {
            let button = Button::parse(name)
                .ok_or_else(|| format!("unknown pad button {name}; {}", HELP[1]))?;
            let action = arg(1)?;
            let mut rt = RUNTIME
                .lock()
                .map_err(|_| "controller runtime lock poisoned".to_owned())?;
            match action {
                "down" => rt.injected.set(button, true),
                "up" => rt.injected.set(button, false),
                "tap" => {
                    rt.injected.set(button, true);
                    rt.taps.push(button);
                }
                other => {
                    return Err(format!("pad action must be down, up or tap, not {other}"));
                }
            }
            Ok(json!({ "ok": true }).to_string())
        }
    }
}
