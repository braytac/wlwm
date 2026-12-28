//! Íconos ya dibujados. El hilo de E/S trae los de las aplicaciones; los símbolos son propios.

use std::collections::{HashMap, HashSet};

use wlwm_theme::{Color, StartLogo};
use wlwm_ui::{
    Image,
    image::{Fit, decode},
};

/// Se vacía al llegar a este número: con varios monitores y escalas se acumularían.
const MAX: usize = 2048;

macro_rules! symbols {
    ($($name:ident = $file:literal),* $(,)?) => {
        /// Símbolos de un color.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Symbol {
            $($name,)*
        }

        impl Symbol {
            #[cfg(test)]
            const ALL: &[Self] = &[$(Self::$name),*];

            fn svg(self) -> &'static [u8] {
                match self {
                    $(Self::$name => include_bytes!(concat!("../assets/", $file, ".svg")),)*
                }
            }
        }
    };
}

symbols! {
    App = "app",
    Back = "back",
    Battery = "battery",
    Bell = "bell",
    Bluetooth = "bluetooth",
    Brightness = "brightness",
    Charging = "charging",
    Check = "check",
    ChevronDown = "chevron_down",
    ChevronUp = "chevron_up",
    Close = "close",
    Document = "document",
    Ethernet = "ethernet",
    Folder = "folder",
    Gear = "gear",
    Lock = "lock",
    Menu = "menu",
    Moon = "moon",
    Next = "next",
    Notices = "notices",
    NoticesNew = "notices_new",
    Offline = "offline",
    Open = "open",
    Pictures = "pictures",
    Pin = "pin",
    Power = "power",
    Radio = "radio",
    Restart = "restart",
    Search = "search",
    SignOut = "sign_out",
    Start = "start",
    Suspend = "suspend",
    TaskView = "task_view",
    TriangleDown = "triangle_down",
    TriangleUp = "triangle_up",
    Unpin = "unpin",
    User = "user",
    Volume0 = "volume_0",
    Volume1 = "volume_1",
    Volume2 = "volume_2",
    Volume3 = "volume_3",
    VolumeMute = "volume_mute",
    Warning = "warning",
    Wifi1 = "wifi_1",
    Wifi2 = "wifi_2",
    Wifi3 = "wifi_3",
    Wifi4 = "wifi_4",
}

/// Pide el logotipo del tema de íconos activo. No puede ser el nombre de un ícono: tiene una barra.
pub const LOGO: &str = "tema/start-here";

const WINDOWS_11: &[u8] = include_bytes!("../assets/windows_11.svg");

/// Ícono de una aplicación, por su nombre en el tema o su ruta.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IconKey {
    pub name: String,
    /// Carpeta del programa donde buscar antes que en el tema.
    pub folder: Option<String>,
    /// Los símbolos de un color toman el del texto que tienen al lado.
    pub tint: Option<Color>,
    /// Lado lógico y en píxeles.
    pub size: u32,
    pub pixels: u32,
}

#[derive(Default)]
pub struct Images {
    scale: f64,
    icons: HashMap<IconKey, Image>,
    symbols: HashMap<(Symbol, u32, Color), Image>,
    asked: HashSet<IconKey>,
    wanted: Vec<IconKey>,
}

impl Images {
    /// Escala del monitor para el que se dibuja a continuación.
    pub fn set_scale(&mut self, scale: f64) {
        self.scale = scale;
    }

    fn pixels(&self, size: i32) -> u32 {
        (f64::from(size) * self.scale).round().max(1.0) as u32
    }

    /// `None` si todavía no llegó; queda pedido.
    pub fn icon(&mut self, name: &str, size: i32) -> Option<Image> {
        self.icon_in(name, None, size, None)
    }

    /// Como [`Images::icon`], con la carpeta y el color de los símbolos.
    pub fn icon_in(
        &mut self,
        name: &str,
        folder: Option<&str>,
        size: i32,
        color: Option<Color>,
    ) -> Option<Image> {
        let key = IconKey {
            name: name.to_owned(),
            folder: folder.map(str::to_owned),
            tint: color.filter(|_| name.trim_end_matches(".svg").ends_with("-symbolic")),
            size: size.max(1) as u32,
            pixels: self.pixels(size),
        };
        if let Some(image) = self.icons.get(&key) {
            return Some(image.clone());
        }
        if self.asked.insert(key.clone()) {
            self.wanted.push(key);
        }
        None
    }

    pub fn symbol(&mut self, symbol: Symbol, size: i32, color: Color) -> Option<Image> {
        let pixels = self.pixels(size);
        if let Some(image) = self.symbols.get(&(symbol, pixels, color)) {
            return Some(image.clone());
        }
        let image = decode(symbol.svg(), pixels, pixels, Fit::Contain)
            .ok()?
            .tinted(color);
        if self.symbols.len() >= MAX {
            self.symbols.clear();
        }
        self.symbols.insert((symbol, pixels, color), image.clone());
        Some(image)
    }

    /// Un logotipo que viene con wlwm, con sus colores.
    pub fn logo(&mut self, logo: StartLogo, size: i32) -> Option<Image> {
        let (name, svg) = match logo {
            StartLogo::Windows11 => ("wlwm/windows-11", WINDOWS_11),
        };
        let key = IconKey {
            name: name.into(),
            folder: None,
            tint: None,
            size: size.max(1) as u32,
            pixels: self.pixels(size),
        };
        if let Some(image) = self.icons.get(&key) {
            return Some(image.clone());
        }
        let image = decode(svg, key.pixels, key.pixels, Fit::Contain).ok()?;
        self.insert(key, image.clone());
        Some(image)
    }

    /// Íconos que faltan pedir al hilo de E/S.
    pub fn take_wanted(&mut self) -> Vec<IconKey> {
        std::mem::take(&mut self.wanted)
    }

    pub fn insert(&mut self, key: IconKey, image: Image) {
        if self.icons.len() >= MAX {
            self.clear();
        }
        self.icons.insert(key, image);
    }

    /// Cambió el tema de íconos o las aplicaciones instaladas.
    pub fn clear(&mut self) {
        self.icons.clear();
        self.asked.clear();
        self.wanted.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_are_valid_and_tinted() {
        let mut images = Images::default();
        images.set_scale(1.5);
        for symbol in Symbol::ALL {
            let image = images.symbol(*symbol, 16, Color::rgb(255, 0, 0)).unwrap();
            assert_eq!(image.size(), (24, 24));
            // Azul, verde, rojo, opacidad.
            let painted = image.data().chunks(4).filter(|pixel| pixel[3] > 128).count();
            assert!(painted > 0, "{symbol:?} está vacío");
            assert!(
                image
                    .data()
                    .chunks(4)
                    .all(|p| p[0] == 0 && p[1] == 0 && p[2] == p[3])
            );
        }
    }

    #[test]
    fn own_logos_keep_their_colors() {
        let mut images = Images::default();
        images.set_scale(1.5);
        let image = images.logo(StartLogo::Windows11, 24).unwrap();
        assert_eq!(image.size(), (36, 36));
        // Celeste, en el centro del primer cuadro.
        let at = 4 * (9 * 36 + 9);
        let [blue, green, red, alpha] = image.data()[at..at + 4] else {
            unreachable!()
        };
        assert!(blue > green && green > red && alpha == 255);
        assert!(images.take_wanted().is_empty());
    }

    #[test]
    fn an_icon_is_asked_once() {
        let mut images = Images::default();
        images.set_scale(2.0);
        assert!(images.icon("foot", 24).is_none());
        assert!(images.icon("foot", 24).is_none());
        let wanted = images.take_wanted();
        assert_eq!((wanted.len(), wanted[0].pixels), (1, 48));
        images.insert(wanted[0].clone(), Image::from_rgba(vec![0; 4], 1, 1).unwrap());
        assert!(images.icon("foot", 24).is_some());
        assert!(images.take_wanted().is_empty());
    }
}
