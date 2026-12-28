//! Datos del equipo.

use wlwm_ui::Rect;

use crate::{
    applets::Applet,
    control::{Id, Ui, Value},
    data::Need,
    dialogs::{Pages, missing},
    view::Cx,
};

pub struct System;

/// Memoria con una cifra decimal, en la unidad que le queda bien.
fn size(kibibytes: u64, comma: bool) -> String {
    let megabytes = kibibytes as f64 / 1024.0;
    let text = if megabytes >= 1024.0 {
        format!("{:.1} GB", megabytes / 1024.0)
    } else {
        format!("{megabytes:.0} MB")
    };
    if comma { text.replace('.', ",") } else { text }
}

impl Pages for System {
    fn applet(&self) -> Applet {
        Applet::System
    }

    fn needs(&self) -> &'static [Need] {
        &[Need::Machine]
    }

    fn height(&self) -> u32 {
        420
    }

    fn tabs(&self, _: &Cx) -> Vec<&'static str> {
        vec!["system.general"]
    }

    fn page(&mut self, _: &str, ui: &mut Ui, cx: &Cx) {
        let Some(machine) = cx.data.machine.ready() else {
            let text = cx.t("system.reading");
            missing(ui, &cx.data.machine, text, text);
            return;
        };
        let logos = [machine.logo.as_str(), "distributor-logo", "computer"];
        let names = if machine.logo.is_empty() {
            &logos[1..]
        } else {
            &logos[..]
        };
        let logo = ui.icons.find(names, None, 96, ui.scale);
        ui.image(Rect::new(32.0, 40.0, 96.0, 96.0), logo);
        let mut y = 24.0;
        let mut section = |ui: &mut Ui, title: &str, lines: &[String]| {
            ui.text(160.0, y, 212.0, title);
            y += 16.0;
            for line in lines.iter().filter(|line| !line.is_empty()) {
                // Los nombres de las placas suelen ser largos.
                let rows = if ui.text_width(line, false) > 196.0 { 2 } else { 1 };
                ui.paragraph(174.0, y, 198.0, rows, line);
                y += 15.0 * rows as f32;
            }
            y += 12.0;
        };
        let system = [
            machine.system.clone(),
            machine.version.clone(),
            machine.kernel.clone(),
        ];
        section(ui, cx.t("system.system"), &system);
        section(ui, cx.t("system.name"), std::slice::from_ref(&machine.host));
        let cores = cx.texts.with("system.cores", &machine.cores.to_string());
        let memory = size(machine.memory, cx.texts.spanish);
        let memory = cx.texts.with("system.memory", &memory);
        section(
            ui,
            cx.t("system.computer"),
            &[machine.processor.clone(), cores, memory],
        );
        if !machine.graphics.is_empty() {
            section(ui, cx.t("system.graphics"), &machine.graphics);
        }
    }

    fn event(&mut self, _: Id, _: Value, _: &mut Cx) {}

    fn is_dirty(&self, _: &Cx) -> bool {
        false
    }

    fn apply(&mut self, _: &mut Cx) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_written_like_the_language() {
        assert_eq!(size(16_252_928, true), "15,5 GB");
        assert_eq!(size(16_252_928, false), "15.5 GB");
        assert_eq!(size(524_288, true), "512 MB");
    }
}
