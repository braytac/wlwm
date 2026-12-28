//! Lo que el panel de control consulta y prueba de los monitores, y el apagado de pantallas.

use std::time::Duration;

use smithay::reexports::calloop::{
    RegistrationToken,
    timer::{TimeoutAction, Timer},
};
use tracing::{info, warn};
use wlwm_config::Output as Config;
use wlwm_ipc::{Output, OutputSettings, TRIAL};

use crate::Wlwm;

/// Ajustes de monitores a prueba.
pub(crate) struct Trial {
    /// A los que se vuelve.
    before: Vec<Config>,
    timer: RegistrationToken,
}

impl Trial {
    pub(crate) fn before(&self) -> &[Config] {
        &self.before
    }
}

/// Un monitor y sus modos, el preferido primero. Los apagados también cuentan.
pub struct Connected {
    pub name: String,
    pub modes: Vec<wlwm_config::Mode>,
}

impl Wlwm {
    pub(crate) fn describe_outputs(&mut self) -> Vec<Output> {
        let connected = self
            .with_backend(|backend, _| backend.connected())
            .unwrap_or_default();
        let known = connected.into_iter().map(|monitor| (monitor.name, monitor.modes));
        // Los que no son de hardware solo existen acá.
        let all: Vec<_> = if known.len() == 0 {
            let mode = |output: &smithay::output::Output| {
                let mode = output.current_mode()?;
                Some(wlwm_config::Mode {
                    width: mode.size.w.try_into().ok()?,
                    height: mode.size.h.try_into().ok()?,
                    refresh: Some(f64::from(mode.refresh) / 1000.0),
                })
            };
            self.outputs()
                .map(|output| (output.name(), mode(output).into_iter().collect()))
                .collect()
        } else {
            known.collect()
        };
        all.into_iter()
            .map(|(name, modes)| {
                let on = self.outputs().find(|output| output.name() == name);
                let rect = on.map(|output| self.output_rect(output));
                let mode = on.and_then(|output| output.current_mode()).map(|mode| {
                    let refresh = f64::from(mode.refresh) / 1000.0;
                    format!("{}x{}@{refresh}", mode.size.w, mode.size.h)
                });
                let configured = self.config.output(&name);
                Output {
                    settings: OutputSettings {
                        enabled: on.is_some(),
                        mode,
                        scale: configured.map_or(1.0, |config| config.scale),
                        rotation: configured.map_or(0, |config| config.rotation),
                        position: rect.map(|rect| [rect.loc.x, rect.loc.y]),
                        name,
                    },
                    modes: modes.iter().map(ToString::to_string).collect(),
                    size: rect.map_or((0, 0), |rect| (rect.size.w, rect.size.h)),
                }
            })
            .collect()
    }

    /// La configuración con `outputs`, o por qué no se puede usar.
    pub(crate) fn check_outputs(
        &mut self,
        outputs: Vec<OutputSettings>,
    ) -> Result<wlwm_config::Config, String> {
        let parsed: Result<Vec<Config>, String> = outputs
            .into_iter()
            .map(|output| {
                let mode = output.mode.as_deref().map(str::parse).transpose();
                Ok(Config {
                    mode: mode.map_err(|()| format!("{}: modo inválido", output.name))?,
                    name: output.name,
                    enabled: output.enabled,
                    scale: output.scale,
                    rotation: output.rotation,
                    position: output.position,
                })
            })
            .collect();
        let config = self.config.with_outputs(parsed?)?;
        let lit = self
            .describe_outputs()
            .iter()
            .filter(|output| {
                config
                    .output(&output.settings.name)
                    .is_none_or(|output| output.enabled)
            })
            .count();
        if lit == 0 {
            return Err("tiene que quedar un monitor encendido".into());
        }
        Ok(config)
    }

    /// Aplica `outputs` por un rato. Si nadie confirma, vuelve lo anterior.
    pub fn try_outputs(&mut self, outputs: Vec<OutputSettings>) -> Result<(), String> {
        let config = self.check_outputs(outputs)?;
        let before = match self.trial.take() {
            Some(trial) => {
                self.loop_handle.remove(trial.timer);
                trial.before
            }
            None => self.config.outputs.clone(),
        };
        let timer = Timer::from_duration(Duration::from_secs(TRIAL));
        let timer = self
            .loop_handle
            .insert_source(timer, |_, _, state| {
                info!("nadie confirmó los monitores: vuelven los de antes");
                state.finish_trial(false);
                TimeoutAction::Drop
            })
            .map_err(|error| error.to_string())?;
        self.trial = Some(Trial { before, timer });
        self.config = config;
        self.use_outputs();
        Ok(())
    }

    pub fn end_trial(&mut self, keep: bool) {
        if let Some(trial) = &self.trial {
            self.loop_handle.remove(trial.timer);
        }
        self.finish_trial(keep);
    }

    fn finish_trial(&mut self, keep: bool) {
        if let Some(trial) = self.trial.take()
            && !keep
        {
            self.config.outputs = trial.before;
            self.use_outputs();
        }
    }

    pub(crate) fn use_outputs(&mut self) {
        self.place_outputs();
        self.with_backend(|backend, state| backend.configure(state));
        self.queue_redraw();
    }

    pub(crate) fn turn_screens_off(&mut self) {
        if self.nested || self.screens_off {
            return;
        }
        self.screens_off = true;
        self.with_backend(|backend, _| backend.turn_off());
    }

    /// Cualquier tecla o movimiento las vuelve a encender.
    pub(crate) fn turn_screens_on(&mut self) {
        if self.screens_off {
            self.screens_off = false;
            self.reset_frames();
            self.queue_redraw();
        }
    }

    /// Un cambio del archivo no corta la prueba, salvo que toque los monitores.
    pub(crate) fn keep_trial(&mut self, config: &mut wlwm_config::Config) {
        let Some(trial) = &self.trial else {
            return;
        };
        if trial.before() == config.outputs {
            config.outputs = self.config.outputs.clone();
        } else {
            warn!("cambió la configuración de los monitores: termina la prueba");
            self.end_trial(true);
        }
    }
}
