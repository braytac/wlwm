use super::App;
use crate::{audio::Audio, bus::Update};

impl App {
    pub fn audio_changed(&mut self, _audio: Option<Audio>) {}

    pub fn system_changed(&mut self, _update: Update) {}
}
