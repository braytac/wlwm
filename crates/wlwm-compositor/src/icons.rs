//! Ícono de cada programa, para las barras de título y Alt+Tab. Los busca y los lee otro hilo.

use std::{collections::HashMap, sync::mpsc, thread};

use smithay::reexports::calloop::{
    LoopHandle,
    channel::{self, Sender},
};
use tracing::warn;
use wlwm_ui::{
    Image,
    image::{self, Fit},
};
use wlwm_xdg::{apps::Apps, dirs::Dirs, icons, locale::Locale, matching};

use crate::Wlwm;

/// Para una ventana sin programa conocido, o sin ícono.
const APP: &[u8] = include_bytes!("../../wlwm-desktop/assets/app.svg");
/// Un cliente que cambia de `app_id` sin parar no puede llenar la memoria.
const MAX: usize = 512;
const MAX_NAME: usize = 256;

enum Request {
    Themes(Vec<String>),
    /// `app_id` y lado en píxeles.
    Find(String, u32),
}

#[derive(Default)]
pub(crate) struct Icons {
    /// `None` mientras se busca.
    found: HashMap<(String, u32), Option<Image>>,
    /// Se crea con la primera ventana.
    requests: Option<mpsc::Sender<Request>>,
}

impl Icons {
    /// Empieza a buscar en otros temas y olvida lo encontrado.
    pub fn reset(&mut self, themes: &[String]) {
        self.found.clear();
        self.ask(Request::Themes(themes.to_vec()));
    }

    fn ask(&self, request: Request) {
        if let Some(requests) = &self.requests
            && requests.send(request).is_err()
        {
            warn!("el hilo que busca íconos terminó");
        }
    }

    /// Ícono de un programa con `size` de lado a `scale`. `None` si todavía no llegó: cuando
    /// llega se pide otro cuadro.
    pub fn get(
        &mut self,
        app_id: &str,
        size: i32,
        scale: f64,
        themes: &[String],
        handle: &LoopHandle<'static, Wlwm>,
    ) -> Option<Image> {
        if self.requests.is_none() {
            self.requests = start(handle);
            self.ask(Request::Themes(themes.to_vec()));
        }
        let pixels = (f64::from(size) * scale).round().clamp(1.0, 512.0) as u32;
        let app_id = if app_id.len() > MAX_NAME { "" } else { app_id };
        let key = (app_id.to_owned(), pixels);
        if let Some(found) = self.found.get(&key) {
            return found.clone();
        }
        if self.found.len() >= MAX {
            self.found.clear();
        }
        self.ask(Request::Find(key.0.clone(), pixels));
        self.found.insert(key, None);
        None
    }
}

impl Wlwm {
    /// Ícono de la ventana con este `app_id`, si ya se encontró.
    pub(crate) fn icon(&mut self, app_id: &str, size: i32, scale: f64) -> Option<Image> {
        self.icons
            .get(app_id, size, scale, &self.skin.themes.icons, &self.loop_handle)
    }
}

fn start(handle: &LoopHandle<'static, Wlwm>) -> Option<mpsc::Sender<Request>> {
    let (requests, receiver) = mpsc::channel();
    let (responses, icons) = channel::channel();
    handle
        .insert_source(icons, |event, _, state| {
            if let channel::Event::Msg((key, image)) = event {
                state.icons.found.insert(key, Some(image));
                state.queue_redraw();
            }
        })
        .inspect_err(|error| warn!(%error, "las ventanas no van a tener ícono"))
        .ok()?;
    thread::spawn(move || search(&receiver, &responses));
    Some(requests)
}

fn search(requests: &mpsc::Receiver<Request>, responses: &Sender<((String, u32), Image)>) {
    let dirs = Dirs::from_env();
    let locale = Locale::from_env();
    let mut icons = icons::Icons::new(&dirs, &[]);
    let mut apps = Apps::default();
    while let Ok(request) = requests.recv() {
        let (app_id, pixels) = match request {
            Request::Themes(themes) => {
                icons = icons::Icons::new(&dirs, &themes);
                continue;
            }
            Request::Find(app_id, pixels) => (app_id, pixels),
        };
        let mut id = matching::find(&app_id, &apps);
        if id.is_none() && !app_id.is_empty() {
            // Pudo instalarse después de la última lectura.
            apps = Apps::scan(&dirs, &locale);
            id = matching::find(&app_id, &apps);
        }
        let path =
            id.and_then(|id| apps.get(&id)?.icon.clone())
                .and_then(|name| match name.starts_with('/') {
                    true => Some(name.into()),
                    false => icons.find(&name, pixels, 1),
                });
        let image = path
            .and_then(|path| image::load(&path, pixels, pixels, Fit::Contain).ok())
            .or_else(|| image::decode(APP, pixels, pixels, Fit::Contain).ok());
        if let Some(image) = image
            && responses.send(((app_id, pixels), image)).is_err()
        {
            return;
        }
    }
}
