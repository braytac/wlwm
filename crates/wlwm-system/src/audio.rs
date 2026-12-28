//! Volumen, por el protocolo de PulseAudio, que PipeWire también atiende.
//!
//! Un hilo habla con el servidor y otro espera sus avisos. Ninguno usa CPU en reposo.

use std::{
    ffi::CString,
    io::{self, BufReader},
    os::unix::net::UnixStream,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

use pulseaudio::protocol::{
    self as pulse, AuthParams, AuthReply, ChannelVolume, Command as Pulse, CommandReply, Prop, Props,
    ProtocolError, ServerInfo, SetClientNameReply, SetDeviceMuteParams, SetDeviceVolumeParams,
    SetStreamVolumeParams, SinkInfo, SinkInputInfo, SubscriptionMask, Volume,
};
use tracing::{info, warn};

/// Lo que mide la clave con la que se entra.
const COOKIE: usize = 256;
/// Salida que PulseAudio inventa si el equipo no tiene ninguna.
const NO_HARDWARE: &[u8] = b"auto_null";
/// Esperas entre intentos de conectar. Después solo se intenta al abrir un panel.
const RETRIES: [u64; 6] = [1, 2, 4, 8, 16, 32];
/// Un paso de las teclas de volumen, como en Windows.
pub const STEP: i32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Audio {
    /// De la salida en uso. Puede pasar de 100.
    pub percent: u32,
    pub muted: bool,
    pub outputs: Vec<Output>,
    pub streams: Vec<Stream>,
}

/// Parlantes, auriculares o un monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// Nombre interno, para elegirla.
    pub id: String,
    pub name: String,
    pub in_use: bool,
}

/// Un programa que está sonando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stream {
    pub id: u32,
    pub name: String,
    pub icon: Option<String>,
    pub percent: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Vuelve a leer todo, o a conectar si se había cortado.
    Refresh,
    SetVolume(u32),
    /// Sube o baja, y activa el sonido si estaba en silencio.
    Step(i32),
    ToggleMute,
    SelectOutput(String),
    SetStream(u32, u32),
    /// Se cortó la conexión.
    Lost,
}

/// Arranca los hilos. `changed` recibe el estado, o nada si no hay sonido.
pub fn start(changed: impl Fn(Option<Audio>) -> bool + Send + 'static) -> Sender<Command> {
    let (sender, receiver) = mpsc::channel();
    let own = sender.clone();
    thread::spawn(move || {
        let mut retries = RETRIES.iter();
        loop {
            match Server::connect(&own) {
                Ok(mut server) => {
                    info!("sonido conectado");
                    retries = RETRIES.iter();
                    let ended = server.serve(&receiver, &changed);
                    if !changed(None) || ended {
                        return;
                    }
                }
                Err(error) => {
                    info!(%error, "sin servidor de sonido");
                    if !changed(None) {
                        return;
                    }
                }
            }
            // Lo pedido mientras no había servidor ya no tiene sentido.
            let waited = match retries.next() {
                Some(seconds) => receiver.recv_timeout(Duration::from_secs(*seconds)).map(|_| ()),
                None => receiver
                    .recv()
                    .map(|_| ())
                    .map_err(|_| RecvTimeoutError::Disconnected),
            };
            if waited == Err(RecvTimeoutError::Disconnected) {
                return;
            }
        }
    });
    sender
}

struct Server {
    stream: BufReader<UnixStream>,
    version: u16,
    sequence: u32,
}

impl Server {
    fn connect(events: &Sender<Command>) -> Result<Self, ProtocolError> {
        // Otra conexión para los avisos: así no se mezclan con las respuestas.
        let mut listener = Self::open()?;
        listener.order(&Pulse::Subscribe(
            SubscriptionMask::SINK | SubscriptionMask::SINK_INPUT | SubscriptionMask::SERVER,
        ))?;
        let events = events.clone();
        thread::spawn(move || {
            while pulse::read_command_message(&mut listener.stream, listener.version).is_ok() {
                if events.send(Command::Refresh).is_err() {
                    return;
                }
            }
            let _ = events.send(Command::Lost);
        });
        Self::open()
    }

    fn open() -> Result<Self, ProtocolError> {
        let missing = || io::Error::from(io::ErrorKind::NotFound);
        let path = pulseaudio::socket_path_from_env().ok_or_else(missing)?;
        let cookie = pulseaudio::cookie_path_from_env().and_then(|path| std::fs::read(path).ok());
        // PulseAudio corta la conexión si no mide justo esto, aunque no la necesite.
        let mut cookie = cookie.unwrap_or_default();
        cookie.resize(COOKIE, 0);
        let mut server = Self {
            stream: BufReader::new(UnixStream::connect(path)?),
            version: pulse::MAX_VERSION,
            sequence: 0,
        };
        let reply: AuthReply = server.ask(&Pulse::Auth(AuthParams {
            version: pulse::MAX_VERSION,
            supports_shm: false,
            supports_memfd: false,
            cookie,
        }))?;
        server.version = reply.version.min(pulse::MAX_VERSION);
        let mut props = Props::new();
        props.set(Prop::ApplicationName, c"wlwm");
        let _: SetClientNameReply = server.ask(&Pulse::SetClientName(props))?;
        Ok(server)
    }

    fn write(&mut self, command: &Pulse) -> Result<(), ProtocolError> {
        self.sequence = self.sequence.wrapping_add(1);
        pulse::write_command_message(self.stream.get_mut(), self.sequence, command, self.version)
    }

    fn ask<T: CommandReply>(&mut self, command: &Pulse) -> Result<T, ProtocolError> {
        self.write(command)?;
        Ok(pulse::read_reply_message(&mut self.stream, self.version)?.1)
    }

    fn order(&mut self, command: &Pulse) -> Result<(), ProtocolError> {
        self.write(command)?;
        pulse::read_ack_message(&mut self.stream).map(|_| ())
    }

    /// Atiende pedidos hasta que se corta la conexión. Verdadero si ya nadie escucha.
    fn serve(&mut self, commands: &Receiver<Command>, changed: &impl Fn(Option<Audio>) -> bool) -> bool {
        let mut last = None;
        let mut pending = vec![Command::Refresh];
        loop {
            for command in latest(std::mem::take(&mut pending)) {
                match self.run(command) {
                    Ok(()) => {}
                    // Por ejemplo, un programa que dejó de sonar justo.
                    Err(ProtocolError::ServerError(error)) => warn!(?error, "el sonido rechazó un pedido"),
                    Err(error) => {
                        warn!(%error, "se cortó la conexión con el sonido");
                        return false;
                    }
                }
            }
            let state = match self.read() {
                Ok(state) => state,
                Err(ProtocolError::ServerError(_)) => None,
                Err(error) => {
                    warn!(%error, "se cortó la conexión con el sonido");
                    return false;
                }
            };
            if state != last {
                if !changed(state.clone()) {
                    return true;
                }
                last = state;
            }
            match commands.recv() {
                Ok(command) => pending.push(command),
                Err(_) => return true,
            }
            pending.extend(commands.try_iter());
            if pending.contains(&Command::Lost) {
                return false;
            }
        }
    }

    fn sinks(&mut self) -> Result<Vec<SinkInfo>, ProtocolError> {
        let mut sinks: Vec<SinkInfo> = self.ask(&Pulse::GetSinkInfoList)?;
        sinks.retain(|sink| sink.name.as_bytes() != NO_HARDWARE);
        Ok(sinks)
    }

    fn default_name(&mut self) -> Result<Option<CString>, ProtocolError> {
        let info: ServerInfo = self.ask(&Pulse::GetServerInfo)?;
        Ok(info.default_sink_name)
    }

    fn read(&mut self) -> Result<Option<Audio>, ProtocolError> {
        let default = self.default_name()?;
        let sinks = self.sinks()?;
        let Some(sink) = in_use(&sinks, default.as_ref()) else {
            return Ok(None);
        };
        let inputs: Vec<SinkInputInfo> = self.ask(&Pulse::GetSinkInputInfoList)?;
        Ok(Some(Audio {
            percent: percent(&sink.cvolume),
            muted: sink.muted,
            outputs: sinks
                .iter()
                .map(|other| Output {
                    id: other.name.to_string_lossy().into_owned(),
                    name: other
                        .description
                        .as_ref()
                        .unwrap_or(&other.name)
                        .to_string_lossy()
                        .into_owned(),
                    in_use: other.index == sink.index,
                })
                .collect(),
            streams: inputs.iter().filter_map(stream).collect(),
        }))
    }

    fn run(&mut self, command: Command) -> Result<(), ProtocolError> {
        match command {
            Command::Refresh | Command::Lost => Ok(()),
            Command::SelectOutput(id) => match CString::new(id) {
                Ok(name) => self.order(&Pulse::SetDefaultSink(name)),
                Err(_) => Ok(()),
            },
            Command::SetStream(id, target) => {
                let inputs: Vec<SinkInputInfo> = self.ask(&Pulse::GetSinkInputInfoList)?;
                let Some(input) = inputs.iter().find(|input| input.index == id) else {
                    return Ok(());
                };
                self.order(&Pulse::SetSinkInputVolume(SetStreamVolumeParams {
                    index: id,
                    volume: scaled(&input.cvolume, target),
                }))
            }
            Command::SetVolume(_) | Command::Step(_) | Command::ToggleMute => {
                let default = self.default_name()?;
                let sinks = self.sinks()?;
                let Some(sink) = in_use(&sinks, default.as_ref()) else {
                    return Ok(());
                };
                let target = match command {
                    Command::SetVolume(target) => Some(target),
                    Command::Step(step) => {
                        let now = i64::from(percent(&sink.cvolume));
                        Some((now + i64::from(step)).clamp(0, 100) as u32)
                    }
                    _ => None,
                };
                if let Some(target) = target {
                    self.order(&Pulse::SetSinkVolume(SetDeviceVolumeParams {
                        device_index: Some(sink.index),
                        device_name: None,
                        volume: scaled(&sink.cvolume, target),
                    }))?;
                }
                if target.is_none() || sink.muted {
                    self.order(&Pulse::SetSinkMute(SetDeviceMuteParams {
                        device_index: Some(sink.index),
                        device_name: None,
                        mute: !sink.muted,
                    }))?;
                }
                Ok(())
            }
        }
    }
}

fn in_use<'a>(sinks: &'a [SinkInfo], default: Option<&CString>) -> Option<&'a SinkInfo> {
    sinks
        .iter()
        .find(|sink| Some(&sink.name) == default)
        .or(sinks.first())
}

fn stream(input: &SinkInputInfo) -> Option<Stream> {
    // Los sonidos de otros módulos no son de ningún programa.
    if !input.has_volume || !input.volume_writable || input.client_index.is_none() {
        return None;
    }
    let text = |prop| {
        let bytes: &[u8] = input.props.get(prop)?;
        let text = String::from_utf8_lossy(bytes);
        let text = text.trim_end_matches('\0').trim();
        (!text.is_empty()).then(|| text.chars().take(200).collect::<String>())
    };
    Some(Stream {
        id: input.index,
        name: text(Prop::ApplicationName).unwrap_or_else(|| input.name.to_string_lossy().into_owned()),
        icon: text(Prop::ApplicationIconName).or_else(|| text(Prop::ApplicationProcessBinary)),
        percent: percent(&input.cvolume),
    })
}

/// El del canal más alto.
fn percent(volume: &ChannelVolume) -> u32 {
    let highest = volume.channels().iter().map(Volume::as_u32).max().unwrap_or(0);
    let norm = u64::from(Volume::NORM.as_u32());
    ((u64::from(highest) * 100 + norm / 2) / norm) as u32
}

/// Lleva el canal más alto a `percent` y conserva la diferencia con los demás.
fn scaled(volume: &ChannelVolume, percent: u32) -> ChannelVolume {
    let target = u64::from(Volume::NORM.as_u32()) * u64::from(percent.min(100)) / 100;
    let channels = volume.channels();
    let highest = channels
        .iter()
        .map(|channel| u64::from(channel.as_u32()))
        .max()
        .unwrap_or(0);
    let mut scaled = ChannelVolume::empty();
    for channel in channels {
        let value = (u64::from(channel.as_u32()) * target)
            .checked_div(highest)
            .unwrap_or(target);
        scaled.push(Volume::from_u32_clamped(value.min(u32::MAX.into()) as u32));
    }
    scaled
}

/// Al arrastrar llegan muchos volúmenes juntos: de cada cosa vale el último.
fn latest(commands: Vec<Command>) -> Vec<Command> {
    let mut kept: Vec<Command> = Vec::new();
    for command in commands {
        let replaces = |old: &Command| match (old, &command) {
            (Command::SetVolume(_), Command::SetVolume(_)) => true,
            (Command::SetStream(a, _), Command::SetStream(b, _)) => a == b,
            _ => false,
        };
        kept.retain(|old| !replaces(old));
        kept.push(command);
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(channels: &[u32]) -> ChannelVolume {
        let mut volume = ChannelVolume::empty();
        channels
            .iter()
            .for_each(|channel| volume.push(Volume::from_u32_clamped(*channel)));
        volume
    }

    #[test]
    fn the_balance_is_kept() {
        let half_left = volume(&[0x4000, 0x8000]);
        assert_eq!(percent(&half_left), 50);
        assert_eq!(scaled(&half_left, 100), volume(&[0x8000, 0x10000]));
        assert_eq!(scaled(&half_left, 500), volume(&[0x8000, 0x10000]));
        // Desde el silencio no hay diferencia que conservar.
        assert_eq!(scaled(&volume(&[0, 0]), 50), volume(&[0x8000, 0x8000]));
        assert_eq!(percent(&volume(&[])), 0);
        for wanted in 0..=100 {
            assert_eq!(percent(&scaled(&half_left, wanted)), wanted);
        }
    }

    #[test]
    fn only_the_last_value_of_a_drag_counts() {
        use Command::{SetStream, SetVolume, Step};
        let commands = vec![
            SetVolume(1),
            SetStream(7, 1),
            Step(2),
            SetVolume(3),
            SetStream(8, 1),
        ];
        assert_eq!(
            latest(commands),
            [SetStream(7, 1), Step(2), SetVolume(3), SetStream(8, 1)]
        );
    }
}
