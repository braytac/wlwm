//! Maneja wlwm desde una terminal o un script.

use std::io::{Write, stdout};

use anyhow::{Context, bail};
use wlwm_ipc::{Client, Event, Request};
use wlwm_xdg::locale::Locale;

/// Ayuda en el idioma de la sesión.
fn help() -> &'static str {
    match Locale::from_env().language() {
        "es" => include_str!("../locales/help.es.txt"),
        _ => include_str!("../locales/help.en.txt"),
    }
}

fn parse(args: &[&str]) -> Option<Request> {
    Some(match args {
        ["lock"] => Request::Lock,
        ["saver"] => Request::Saver,
        ["screens-off"] => Request::ScreensOff,
        ["show-desktop"] => Request::ShowDesktop,
        ["task-view"] => Request::TaskView,
        ["keyboard", number] => Request::KeyboardLayout(number.parse::<usize>().ok()?.checked_sub(1)?),
        ["outputs"] => Request::Outputs,
        ["events"] => Request::Subscribe,
        ["quit"] => Request::Quit,
        _ => return None,
    })
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if let ["-h" | "--help"] = args[..] {
        print!("{}", help());
        return Ok(());
    }
    let Some(request) = parse(&args) else {
        bail!("{}\n\n{}", args.join(" "), help());
    };
    let mut client = Client::connect().context("no hay un wlwm abierto en esta sesión")?;
    client.send(&request).context("wlwm no recibió la orden")?;
    match request {
        Request::Outputs => {
            let mut answer = None;
            client.listen(|event| {
                if let Event::Outputs(outputs) = event {
                    answer = Some(outputs);
                }
                answer.is_none()
            })?;
            let outputs = answer.context("wlwm no contestó")?;
            writeln!(stdout(), "{}", serde_json::to_string_pretty(&outputs)?)?;
        }
        Request::Subscribe => client.listen(|event| {
            // Termina también si quien leía la salida se fue.
            serde_json::to_string(&event).is_ok_and(|line| writeln!(stdout(), "{line}").is_ok())
        })?,
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        assert_eq!(parse(&["lock"]), Some(Request::Lock));
        assert_eq!(parse(&["keyboard", "2"]), Some(Request::KeyboardLayout(1)));
        for wrong in [&["keyboard", "0"][..], &["keyboard"], &["lock", "x"], &[]] {
            assert_eq!(parse(wrong), None, "{wrong:?}");
        }
    }
}
