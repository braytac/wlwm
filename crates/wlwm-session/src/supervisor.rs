//! Abre los programas de la sesión y espera. Un solo hilo decide; los demás le avisan.

use std::{
    ffi::OsString,
    io::{self, BufRead, BufReader},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{ChildStdout, Command, Stdio},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use rustix::process::{Signal, getpid, set_child_subreaper};
use signal_hook::{
    consts::{SIGCHLD, SIGHUP, SIGINT, SIGTERM},
    iterator::Signals,
};
use tracing::{error, info, warn};
use wlwm_config::{Config, Render};
use wlwm_ipc::{Client, Event};
use wlwm_xdg::{autostart, dirs::Dirs, launch, locale::Locale, polkit};

use crate::{
    bus::{self, Bus},
    craft, processes, setup,
};

/// Espera más larga antes de volver a abrir un programa que se cae.
const LONGEST: Duration = Duration::from_secs(30);
/// El que duró esto no viene cayéndose.
const STEADY: Duration = Duration::from_secs(60);
/// logind no retiene la suspensión más de cinco segundos.
const LOCK_TIME: Duration = Duration::from_secs(4);
/// Lo que se espera a D-Bus antes de abrir los programas de inicio automático.
const EXPORT_TIME: Duration = Duration::from_secs(5);
/// Lo que tienen los programas para guardar y salir.
const PATIENCE: Duration = Duration::from_secs(5);

pub enum Message {
    Signal(i32),
    /// Socket del compositor, que ya atiende, y el `DISPLAY` de Xwayland si lo hay.
    Socket(OsString, Option<OsString>),
    /// Los servicios ya conocen el entorno.
    Exported,
    Locked(bool),
    /// El equipo está por suspenderse.
    Sleeping,
    LockAsked,
    /// Puede haber cambiado la configuración.
    Configured,
}

/// Un programa que tiene que estar siempre abierto.
struct Part {
    command: Vec<OsString>,
    /// Se deja de insistir si no aguanta.
    optional: bool,
    pid: Option<i32>,
    started: Instant,
    falls: u32,
    retry: Option<Instant>,
}

impl Part {
    fn new(command: Vec<OsString>, optional: bool) -> Self {
        Self {
            command,
            optional,
            pid: None,
            started: Instant::now(),
            falls: 0,
            retry: None,
        }
    }

    fn open(&mut self, environment: &[(&'static str, OsString)]) {
        self.retry = None;
        self.started = Instant::now();
        let Some((program, arguments)) = self.command.split_first() else {
            return;
        };
        let child = Command::new(program)
            .args(arguments)
            // Uno heredado sería de otro escritorio; el propio viene en `environment`.
            .env_remove("DISPLAY")
            .envs(environment.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::null())
            // Grupo propio: Ctrl+C le llega solo a la sesión, que cierra en orden.
            .process_group(0)
            .spawn();
        match child {
            Ok(child) => self.pid = i32::try_from(child.id()).ok(),
            Err(error) => {
                error!(%error, program = %program.display(), "no se pudo abrir");
                self.fell();
            }
        }
    }

    /// Decide cuándo se abre de nuevo.
    fn fell(&mut self) {
        self.pid = None;
        let wait = next_wait(&mut self.falls, self.started.elapsed());
        let program = self.command.first().map(|program| program.display().to_string());
        if self.optional && self.falls > 3 {
            warn!(program, "se cae siempre: no se abre más");
            return;
        }
        warn!(program, ?wait, "terminó: se abre otra vez");
        self.retry = Some(Instant::now() + wait);
    }
}

/// La primera caída no espera; las que siguen, el doble cada vez.
fn next_wait(falls: &mut u32, lived: Duration) -> Duration {
    if lived >= STEADY {
        *falls = 0;
    }
    *falls += 1;
    match *falls {
        1 => Duration::ZERO,
        falls => Duration::from_secs(1 << (falls - 2).min(5)).min(LONGEST),
    }
}

/// El que está al lado de este, o el que encuentre el sistema.
fn beside(name: &str) -> OsString {
    std::env::current_exe()
        .ok()
        .map(|own| own.with_file_name(name))
        .filter(|path| path.is_file())
        .map_or_else(|| name.into(), PathBuf::into_os_string)
}

fn with_config(name: &str, config: Option<&Path>) -> Vec<OsString> {
    let mut command = vec![beside(name)];
    if let Some(config) = config {
        command.extend(["--config".into(), config.into()]);
    }
    command
}

/// Verdadero si la sesión se cerró porque alguien lo pidió.
pub fn run(config: Option<PathBuf>, render: Option<Render>) -> anyhow::Result<bool> {
    let start = Instant::now();
    // Lo que queda huérfano pasa a ser hijo de la sesión, y se lo encuentra al cerrar.
    if let Err(error) = set_child_subreaper(Some(getpid())) {
        warn!(%error, "al cerrar podría quedar algún programa abierto");
    }
    let (sender, messages) = mpsc::channel();
    watch_signals(sender.clone())?;
    thread::spawn(craft::watch);

    let mut compositor = with_config("wlwm", config.as_deref());
    compositor.push("--print-socket".into());
    if let Some(render) = render {
        compositor.extend(["--render".into(), render.name().into()]);
    }
    let mut child = Command::new(&compositor[0])
        .args(&compositor[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .process_group(0)
        .spawn()
        .context("no se pudo abrir wlwm")?;
    let output = child.stdout.take().context("wlwm no tiene salida")?;
    let told = sender.clone();
    thread::spawn(move || read_socket(output, &told));

    let mut session = Session {
        config,
        compositor: i32::try_from(child.id()).ok(),
        ended_well: false,
        environment: Vec::new(),
        parts: Vec::new(),
        client: None,
        bus: None,
        locked: false,
        sleep_by: None,
        start_by: None,
        start,
        sender,
        agent: None,
        watcher: None,
    };
    let result = session.watch(&messages);
    session.close(&messages);
    result.map(|()| session.ended_well)
}

fn watch_signals(sender: mpsc::Sender<Message>) -> anyhow::Result<()> {
    let mut signals =
        Signals::new([SIGCHLD, SIGHUP, SIGINT, SIGTERM]).context("no se pudieron atender las señales")?;
    thread::spawn(move || {
        for signal in &mut signals {
            if sender.send(Message::Signal(signal)).is_err() {
                return;
            }
        }
    });
    Ok(())
}

/// La primera línea es el socket. Lo demás son mensajes de los programas que abrió wlwm.
fn read_socket(output: ChildStdout, sender: &mpsc::Sender<Message>) {
    let mut output = BufReader::new(output);
    let mut line = String::new();
    // Si no hay línea, wlwm no arrancó: lo avisa el fin de su proceso.
    if output.read_line(&mut line).is_ok_and(|count| count > 0) {
        let _ = sender.send(socket_message(line.trim_end()));
    }
    let _ = io::copy(&mut output, &mut io::stderr());
}

/// La línea de `wlwm --print-socket`: el socket y, si hay Xwayland, una tabulación y `DISPLAY`.
fn socket_message(line: &str) -> Message {
    let (socket, x11) = match line.split_once('\t') {
        Some((socket, x11)) => (socket, Some(x11.into())),
        None => (line, None),
    };
    Message::Socket(socket.into(), x11)
}

struct Session {
    config: Option<PathBuf>,
    compositor: Option<i32>,
    ended_well: bool,
    environment: Vec<(&'static str, OsString)>,
    parts: Vec<Part>,
    client: Option<Client>,
    bus: Option<Bus>,
    locked: bool,
    /// Hasta cuándo se espera el bloqueo para dejar que el equipo se suspenda.
    sleep_by: Option<Instant>,
    /// Hasta cuándo se espera a D-Bus para abrir los programas de inicio automático.
    start_by: Option<Instant>,
    start: Instant,
    sender: mpsc::Sender<Message>,
    /// El agente de polkit abierto, o el que se intentó abrir.
    agent: Option<Part>,
    /// Vigila la configuración para cambiar de agente sin cerrar la sesión.
    watcher: Option<wlwm_config::Watcher>,
}

impl Session {
    /// Vuelve cuando terminó el compositor o se pidió cerrar.
    fn watch(&mut self, messages: &mpsc::Receiver<Message>) -> anyhow::Result<()> {
        loop {
            self.act_on_time();
            let message = match self.next_time() {
                Some(time) => messages.recv_timeout(time.saturating_duration_since(Instant::now())),
                None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match message {
                Ok(Message::Signal(SIGCHLD)) => {
                    if self.collect() {
                        return Ok(());
                    }
                }
                Ok(Message::Signal(signal)) => {
                    info!(signal, "se pidió cerrar la sesión");
                    self.ended_well = true;
                    return Ok(());
                }
                Ok(Message::Socket(display, x11)) => self.open_all(display, x11),
                Ok(Message::Exported) => self.autostart(),
                Ok(Message::Locked(locked)) => self.locked = locked,
                Ok(Message::Sleeping) => {
                    if self.settings().lock.on_suspend && !self.locked {
                        self.lock();
                        self.sleep_by = Some(Instant::now() + LOCK_TIME);
                    } else {
                        self.allow_sleep();
                    }
                }
                Ok(Message::LockAsked) => self.lock(),
                Ok(Message::Configured) => self.agent(),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => bail!("se cortó la comunicación interna"),
            }
        }
    }

    /// Lo próximo que hay que hacer aunque nadie avise.
    fn next_time(&self) -> Option<Instant> {
        let parts = self.parts.iter().chain(&self.agent);
        let retries = parts.filter_map(|part| part.retry);
        retries.chain(self.sleep_by).chain(self.start_by).min()
    }

    fn act_on_time(&mut self) {
        let now = Instant::now();
        for part in self.parts.iter_mut().chain(&mut self.agent) {
            if part.retry.is_some_and(|retry| retry <= now) {
                part.open(&self.environment);
            }
        }
        if self.start_by.is_some_and(|time| time <= now) {
            warn!("D-Bus no contesta: se abren igual los programas de inicio automático");
            self.autostart();
        }
        if let Some(time) = self.sleep_by
            && (self.locked || time <= now)
        {
            if !self.locked {
                error!("el equipo se suspende sin que se haya podido bloquear");
            }
            self.allow_sleep();
        }
    }

    fn settings(&self) -> Config {
        let path = self.config.clone().or_else(wlwm_config::default_path);
        // Si es inválida ya lo avisó el compositor.
        path.and_then(|path| Config::load(&path).ok()).unwrap_or_default()
    }

    fn open_all(&mut self, display: OsString, x11: Option<OsString>) {
        info!(tiempo = ?self.start.elapsed(), "wlwm ya atiende");
        self.environment = vec![("WAYLAND_DISPLAY", display.clone())];
        if let Some(x11) = &x11 {
            self.environment.push(("DISPLAY", x11.clone()));
        }
        if setup::is_nested() {
            self.environment.push((wlwm_ipc::NESTED, "1".into()));
        }
        let config = self.config.as_deref();
        for name in ["wlwm-desktop", "wlwm-shell"] {
            let mut part = Part::new(with_config(name, config), false);
            part.open(&self.environment);
            self.parts.push(part);
        }
        self.listen(&display);
        self.bus = Some(bus::start(display, x11, self.sender.clone()));
        self.start_by = Some(Instant::now() + EXPORT_TIME);
    }

    /// Escucha si la pantalla está bloqueada.
    fn listen(&mut self, display: &OsString) {
        let connected = Client::connect_to(display).and_then(|mut client| {
            client.send(&wlwm_ipc::Request::Subscribe)?;
            Ok((client.try_clone()?, client))
        });
        match connected {
            Ok((reader, client)) => {
                self.client = Some(client);
                let sender = self.sender.clone();
                thread::spawn(move || {
                    let result = reader.listen(|event| match event {
                        Event::Locked(locked) => sender.send(Message::Locked(locked)).is_ok(),
                        _ => true,
                    });
                    if let Err(error) = result {
                        warn!(%error, "se cortó la conexión con wlwm");
                    }
                });
            }
            Err(error) => error!(%error, "no se va a poder bloquear antes de suspender"),
        }
    }

    /// Una sola vez, con el entorno ya avisado.
    fn autostart(&mut self) {
        if self.start_by.take().is_none() {
            return;
        }
        let settings = self.settings();
        self.agent();
        self.watch_config();
        let how = launch::How {
            terminal: settings.programs.terminal,
            token: None,
            env: self.environment.clone(),
        };
        let items = autostart::list(&Dirs::from_env(), &Locale::from_env(), setup::DESKTOP);
        // El agente de polkit ya se abrió, o está apagado: su entrada no lo abre de nuevo.
        let items = items.into_iter().filter(|item| !polkit::is_agent(&item.entry));
        for item in items.filter(|item| item.enabled) {
            info!(programa = %item.id.display(), "inicio automático");
            if let Err(error) = launch::open(&item.entry, &[], &how) {
                error!(%error, programa = %item.id.display(), "no se pudo abrir");
            }
        }
    }

    /// Abre, cambia o cierra el agente de polkit según la configuración.
    fn agent(&mut self) {
        // Antes del inicio automático todavía no se abre nada.
        if self.start_by.is_some() {
            return;
        }
        let programs = self.settings().programs;
        let wanted = programs
            .polkit
            .then(|| polkit::command(&programs.polkit_agent))
            .flatten()
            .map(|command| command.into_iter().map(OsString::from).collect::<Vec<_>>());
        if self.agent.as_ref().map(|part| &part.command) == wanted.as_ref() {
            return;
        }
        if let Some(pid) = self.agent.take().and_then(|part| part.pid) {
            processes::signal(pid, Signal::TERM);
        }
        match wanted {
            Some(command) => {
                let mut part = Part::new(command, true);
                part.open(&self.environment);
                self.agent = Some(part);
            }
            None if programs.polkit => {
                warn!("no hay un agente de polkit: no se va a poder pedir la contraseña para los permisos");
            }
            None => info!("el agente de polkit está apagado en la configuración"),
        }
    }

    fn watch_config(&mut self) {
        let Some(path) = self.config.clone().or_else(wlwm_config::default_path) else {
            return;
        };
        let sender = self.sender.clone();
        let changed = move || {
            let _ = sender.send(Message::Configured);
        };
        match wlwm_config::watch(&path, &[], changed) {
            Ok(watcher) => self.watcher = Some(watcher),
            Err(error) => warn!(%error, "un cambio de agente va a valer desde la próxima sesión"),
        }
    }

    fn lock(&mut self) {
        let sent = self
            .client
            .as_mut()
            .map(|client| client.send(&wlwm_ipc::Request::Lock));
        if !matches!(sent, Some(Ok(()))) {
            error!("no se pudo pedir el bloqueo");
        }
    }

    fn allow_sleep(&mut self) {
        self.sleep_by = None;
        if let Some(bus) = &self.bus {
            bus.ask(bus::Request::Sleep);
        }
    }

    /// Verdadero si terminó el compositor.
    fn collect(&mut self) -> bool {
        let mut over = false;
        for (pid, well) in processes::finished() {
            if self.compositor == Some(pid) {
                self.compositor = None;
                self.ended_well = well;
                over = true;
                if !well {
                    error!("wlwm terminó mal");
                }
            } else if let Some(part) = self
                .parts
                .iter_mut()
                .chain(&mut self.agent)
                .find(|part| part.pid == Some(pid))
            {
                part.fell();
            }
        }
        over
    }

    fn close(&mut self, messages: &mpsc::Receiver<Message>) {
        info!("se cierra la sesión");
        // Los servicios primero, mientras tienen con quién hablar.
        let (done, wait) = mpsc::channel();
        if let Some(bus) = &self.bus
            && bus.ask(bus::Request::Stop(done))
        {
            // Si no contesta, se sigue: lo que queda se corta abajo.
            let _ = wait.recv_timeout(Duration::from_secs(1));
        }
        if let Some(pid) = self.compositor {
            let asked = self
                .client
                .as_mut()
                .is_some_and(|client| client.send(&wlwm_ipc::Request::Quit).is_ok());
            if !asked {
                processes::signal(pid, Signal::TERM);
            }
            let limit = Instant::now() + Duration::from_secs(2);
            while self.compositor.is_some() && Instant::now() < limit {
                let _ = messages.recv_timeout(Duration::from_millis(50));
                let well = self.ended_well;
                self.collect();
                self.ended_well = well;
            }
        }
        processes::end_all(PATIENCE, setup::bus_process());
        // Los programas lo necesitan para despedirse: va último.
        processes::end_all(PATIENCE, None);
        info!("sesión cerrada");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_grow_and_start_over() {
        let mut falls = 0;
        let quick = Duration::from_millis(100);
        let waits: Vec<u64> = (0..8).map(|_| next_wait(&mut falls, quick).as_secs()).collect();
        assert_eq!(waits, [0, 1, 2, 4, 8, 16, 30, 30]);
        assert_eq!(next_wait(&mut falls, STEADY), Duration::ZERO);
    }
}
