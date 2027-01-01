//! Volumen, salida de sonido y volumen de cada programa. Los cambios se oyen al momento.

use wlwm_system::audio::Command;
use wlwm_ui::Rect;

use crate::{
    applets::Applet,
    control::{Id, List, Row, Ui, Value},
    data::Need,
    dialogs::{Pages, missing},
    view::{Action, Cx},
};

#[derive(Default)]
pub struct Sound {
    /// Programa elegido, por su número en el servidor de sonido.
    stream: Option<u32>,
}

impl Pages for Sound {
    fn applet(&self) -> Applet {
        Applet::Sound
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Audio]
    }

    fn tabs(&self, _: &Cx) -> Vec<&'static str> {
        vec!["sound.volume", "sound.programs"]
    }

    fn page(&mut self, tab: &str, ui: &mut Ui, cx: &Cx) {
        let Some(audio) = cx.data.audio.ready() else {
            missing(ui, &cx.data.audio, cx.t("sound.asking"), cx.t("sound.missing"));
            return;
        };
        if tab == "sound.volume" {
            let in_use = audio.outputs.iter().position(|output| output.in_use);
            let name = in_use.map_or("", |index| audio.outputs[index].name.as_str());
            let icon = ui.icons.find(Applet::Sound.icons(), None, 32, ui.scale);
            ui.image(Rect::new(20.0, 16.0, 32.0, 32.0), icon);
            ui.text(66.0, 24.0, 300.0, name);
            ui.group(15.0, 58.0, 356.0, 106.0, cx.t("sound.device_volume"));
            ui.text(66.0, 84.0, 30.0, cx.t("sound.low"));
            ui.slider("volume", 100.0, 82.0, 180.0, audio.percent.min(100) as i32, 100);
            ui.text(286.0, 84.0, 30.0, cx.t("sound.high"));
            ui.text(324.0, 84.0, 44.0, &format!("{} %", audio.percent));
            ui.check("mute", 66.0, 126.0, cx.t("sound.mute"), audio.muted);
            ui.group(15.0, 174.0, 356.0, 62.0, cx.t("sound.output"));
            let names: Vec<String> = audio.outputs.iter().map(|output| output.name.clone()).collect();
            ui.enable(!names.is_empty());
            ui.combo("output", 27.0, 198.0, 332.0, names, in_use);
            ui.enable(true);
            return;
        }
        ui.text(15.0, 14.0, 354.0, cx.t("sound.playing"));
        let selected = audio
            .streams
            .iter()
            .position(|stream| Some(stream.id) == self.stream);
        let mut rows = Vec::new();
        for stream in &audio.streams {
            let names = [
                stream.icon.as_deref().unwrap_or("audio-x-generic"),
                "audio-x-generic",
            ];
            rows.push(Row {
                icon: ui.icons.find(&names, None, 16, ui.scale),
                cells: vec![stream.name.clone(), format!("{} %", stream.percent)],
                ..Row::default()
            });
        }
        let list = List {
            columns: vec![
                (cx.t("sound.program").to_owned(), 260.0),
                (cx.t("sound.volume").to_owned(), 92.0),
            ],
            rows: rows.into(),
            selected,
            ..List::default()
        };
        ui.list("streams", Rect::new(15.0, 32.0, 354.0, 180.0), list);
        if audio.streams.is_empty() {
            ui.enable(false);
            ui.text(24.0, 56.0, 330.0, cx.t("sound.silence"));
            ui.enable(true);
        }
        if let Some(stream) = selected.and_then(|index| audio.streams.get(index)) {
            ui.group(15.0, 222.0, 356.0, 70.0, &stream.name);
            ui.text(66.0, 246.0, 30.0, cx.t("sound.low"));
            ui.slider("stream", 100.0, 244.0, 180.0, stream.percent.min(100) as i32, 100);
            ui.text(286.0, 246.0, 30.0, cx.t("sound.high"));
        }
    }

    fn event(&mut self, id: Id, value: Value, cx: &mut Cx) {
        let Some(audio) = cx.data.audio.ready() else {
            return;
        };
        let percent = |value: i32| value.clamp(0, 100) as u32;
        let command = match (id.0, value) {
            ("volume", Value::Number(value)) => Command::SetVolume(percent(value)),
            ("mute", _) => Command::ToggleMute,
            ("output", Value::Pick(row)) => match audio.outputs.get(row) {
                Some(output) => Command::SelectOutput(output.id.clone()),
                None => return,
            },
            ("streams", Value::Pick(row)) => {
                self.stream = audio.streams.get(row).map(|stream| stream.id);
                return;
            }
            ("stream", Value::Number(value)) => match self.stream {
                Some(stream) => Command::SetStream(stream, percent(value)),
                None => return,
            },
            _ => return,
        };
        cx.act(Action::Audio(command));
    }

    fn is_dirty(&self, _: &Cx) -> bool {
        false
    }

    fn apply(&mut self, _: &mut Cx) {}
}
