//! Descarga del fondo por defecto de la skin, con `curl` y en un hilo aparte.

use std::{
    fs, io,
    path::Path,
    process::{Command, Stdio},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

use tracing::{info, warn};
use wlwm_theme::Wallpaper;
use wlwm_ui::image::{self, Fit};

/// Esperas antes de volver a probar: al iniciar la sesión puede no haber red todavía.
const RETRIES: [Duration; 4] = [
    Duration::from_secs(10),
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(30 * 60),
];
/// Tamaño máximo, en bytes: el mismo que acepta quien lo dibuja.
const MAX_BYTES: &str = "134217728";

/// Descarga lo que se le pida y llama a `done` cuando está. Un pedido nuevo reemplaza al que estaba
/// esperando para reintentar. Termina cuando se suelta.
pub fn start(done: impl Fn() + Send + 'static) -> mpsc::Sender<Wallpaper> {
    let (sender, requests) = mpsc::channel();
    thread::spawn(move || {
        let mut next = requests.recv().ok();
        while let Some(wanted) = next {
            next = attend(&wanted, &requests, &RETRIES, &done);
        }
    });
    sender
}

/// Atiende un pedido y devuelve el que sigue.
fn attend(
    wanted: &Wallpaper,
    requests: &mpsc::Receiver<Wallpaper>,
    retries: &[Duration],
    done: &impl Fn(),
) -> Option<Wallpaper> {
    let mut waits = retries.iter();
    loop {
        match fetch(wanted) {
            Ok(()) => {
                info!(url = wanted.url, "se descargó el fondo");
                done();
                break;
            }
            Err(error) => warn!(url = wanted.url, error, "no se pudo descargar el fondo"),
        }
        let Some(wait) = waits.next() else { break };
        match requests.recv_timeout(*wait) {
            Ok(newer) => return Some(newer),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
    requests.recv().ok()
}

fn fetch(wanted: &Wallpaper) -> Result<(), String> {
    if wanted.file.is_file() {
        return Ok(());
    }
    replace(wanted)
}

/// Lo descarga aunque ya esté, y pisa lo que haya.
pub fn replace(wanted: &Wallpaper) -> Result<(), String> {
    let folder = wanted.file.parent().ok_or("falta la carpeta")?;
    fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    // Con otro nombre hasta que esté completo, y distinto en cada proceso.
    let partial = wanted.file.with_extension(format!("{}.part", std::process::id()));
    let result = download(&wanted.url, &partial).and_then(|()| {
        // Una dirección que ya no existe puede contestar con una página web.
        image::load(&partial, 16, 16, Fit::Fill).map_err(|error| error.to_string())?;
        fs::rename(&partial, &wanted.file).map_err(|error| error.to_string())
    });
    if result.is_err() {
        // Puede no haber llegado a existir.
        let _ = fs::remove_file(&partial);
    }
    result
}

fn download(url: &str, to: &Path) -> Result<(), String> {
    let output = Command::new("curl")
        .args(["-fsSL", "--globoff", "--proto", "=http,https"])
        .args([
            "--connect-timeout",
            "20",
            "--speed-limit",
            "1000",
            "--speed-time",
            "30",
        ])
        .args(["--max-filesize", MAX_BYTES, "--output"])
        .arg(to)
        .args(["--url", url])
        .stdin(Stdio::null())
        .output()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => "falta instalar curl".to_owned(),
            _ => format!("curl: {error}"),
        })?;
    if output.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&output.stderr);
    let last = text.lines().rfind(|line| !line.trim().is_empty());
    Err(last.map_or_else(|| format!("curl: {}", output.status), str::to_owned))
}

#[cfg(test)]
mod tests {
    use std::{
        cell::Cell,
        io::{Read, Write},
        net::TcpListener,
    };

    use super::*;

    /// Contesta cada pedido con lo que sigue en `answers`.
    fn serve(answers: Vec<(&'static str, &'static str)>) -> String {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/fondo", server.local_addr().unwrap());
        thread::spawn(move || {
            for (status, body) in answers {
                let (mut client, _) = server.accept().unwrap();
                let _ = client.read(&mut [0; 4096]).unwrap();
                let size = body.len();
                write!(
                    client,
                    "HTTP/1.1 {status}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{body}"
                )
                .unwrap();
            }
        });
        url
    }

    #[test]
    fn retries_until_it_gets_an_image() {
        const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 4 4\"/>";
        let dir = tempfile::tempdir().unwrap();
        let wanted = Wallpaper {
            url: serve(vec![
                ("404 Not Found", ""),
                ("200 OK", "<html>no está</html>"),
                ("200 OK", SVG),
            ]),
            file: dir.path().join("fondos/uno"),
        };
        let (sender, requests) = mpsc::channel();
        let done = Cell::new(0);
        let count = || done.set(done.get() + 1);
        let wait = [Duration::from_millis(1)];
        sender.send(wanted.clone()).unwrap();
        // Falla, y el pedido que esperaba reemplaza al reintento.
        assert_eq!(attend(&wanted, &requests, &wait, &count), Some(wanted.clone()));
        assert_eq!((done.get(), wanted.file.exists()), (0, false));
        drop(sender);
        let (sender, requests) = mpsc::channel();
        let ending = thread::spawn(move || {
            thread::sleep(Duration::from_secs(2));
            drop(sender);
        });
        assert_eq!(attend(&wanted, &requests, &wait, &count), None);
        ending.join().unwrap();
        assert_eq!(done.get(), 1);
        assert_eq!(fs::read_to_string(&wanted.file).unwrap(), SVG);
        // No quedan restos.
        assert_eq!(fs::read_dir(dir.path().join("fondos")).unwrap().count(), 1);
    }
}
