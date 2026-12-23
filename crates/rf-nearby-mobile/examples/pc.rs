//! A computer to try the phone app with, without MoonFiles: `cargo run -p rf-nearby-mobile --example pc -- <folder> [name] [--lan]`.
//! Requests as JSON lines on stdin (`{"do":"me"}`), answers and events as JSON lines on stdout. It takes files from paired
//! devices into `<folder>/inbox`. Without `--lan` it is heard on this PC only, which is enough for the emulator (there this PC is
//! 10.0.2.2: `foolmoon://pair?a=10.0.2.2:<port>&id=<id>&n=<name>`). Its first line says its id and port.

use std::io::{BufRead, Write};
use std::sync::Arc;
use std::time::Duration;

use moonbridge::Core;
use serde_json::{Value, json};

fn main() {
    let lan = std::env::args().any(|a| a == "--lan");
    let mut args = std::env::args().skip(1).filter(|a| a != "--lan");
    let dir = std::path::PathBuf::from(args.next().unwrap_or_else(|| ".".into()));
    let name = args.next().unwrap_or_else(|| "Deneme PC".into());
    let config = rf_nearby::Config {
        name: name.clone(),
        os: "windows".into(),
        state_dir: dir.join("state").to_string_lossy().into_owned(),
        inbox: dir.join("inbox").to_string_lossy().into_owned(),
        auto_accept_trusted: true,
        port: 0,
        discovery: lan,
        everyone_minutes: 60,
        local_only: !lan,
    };
    let core = Arc::new(Core::start(config).expect("the core starts"));
    let say = |v: Value| {
        let mut o = std::io::stdout().lock();
        let _ = writeln!(o, "{v}");
        let _ = o.flush();
    };
    core.call(&json!({ "do": "visibility", "is": "everyone" }));
    say(json!({ "me": core.call(&json!({ "do": "me" })), "name": name }));
    let c = core.clone();
    std::thread::spawn(move || {
        loop {
            if let Some(v) = c.next(Duration::from_secs(1)) {
                let mut o = std::io::stdout().lock();
                let _ = writeln!(o, "{v}");
                let _ = o.flush();
            }
        }
    });
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        match serde_json::from_str::<Value>(&line) {
            Ok(v) => say(json!({ "answer": core.call(&v), "to": v["do"] })),
            Err(e) => say(json!({ "error": e.to_string() })),
        }
    }
    core.stop();
}
