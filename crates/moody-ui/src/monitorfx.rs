//! The monitor fx (X-8): a chain after the monitor section, on the master's outputs only,
//! heard on this machine's monitors (headphone correction, a reference EQ) and never in a
//! render. It is this machine's (`settings.json`), not the document's: no undo step, no
//! journal, the same in every project. A first version: Moody's built-ins only, as a
//! plug-in's state would have to be kept per machine and its instance hosted apart from
//! the document's.
//!
//! The mixer's panels work on it as on any chain: the `fx.*` actions that name one of its
//! slots are done here (`monitor_fx_action`) instead of in the session.

use crate::app::App;
use crate::palette::Choice;
use moody_dsp::fx::{BUILTINS, builtin};
use moody_model::{FxId, FxKind, FxSlot};
use serde_json::Value;

impl App {
    /// The monitor fx, in order.
    pub fn monitor_fx(&self) -> &[FxSlot] {
        &self.machine.monitor_fx
    }

    /// The monitor fx in slot `fx`, if it is one.
    pub(crate) fn monitor_slot(&self, fx: FxId) -> Option<&FxSlot> {
        self.machine.monitor_fx.iter().find(|s| s.id == fx)
    }

    /// Changes the chain: heard at once and kept for this machine.
    fn change_monitor_fx(&mut self, change: impl FnOnce(&mut Vec<FxSlot>) -> Result<(), String>) {
        let mut chain = self.machine.monitor_fx.clone();
        if let Err(why) = change(&mut chain) {
            self.message = why;
            return;
        }
        self.engine.set_monitor_fx(chain.clone());
        if let Err(e) = self.machine.set_monitor_fx(chain) {
            self.message = format!("the monitor fx are not kept: {e}");
        }
    }

    /// `monitor.add_fx`, `monitor.remove_fx` and `monitor.toggle_fx_bypass`.
    pub(crate) fn monitor_fx_command(&mut self, id: &str, args: &Value) {
        let text = |name: &str| args[name].as_str().unwrap_or("").trim().to_string();
        match id {
            "monitor.add_fx" => {
                let kind = text("kind");
                let Some(known) = builtin(&kind) else {
                    let names: Vec<&str> = BUILTINS.iter().map(|b| b.name).collect();
                    self.message = format!("the monitor takes Moody's own fx ({}), not \"{kind}\"", names.join(", "));
                    return;
                };
                let slot = FxSlot::new(FxKind::Builtin { name: known.name.into(), params: Default::default() });
                let fx = slot.id;
                self.change_monitor_fx(|chain| {
                    chain.push(slot);
                    Ok(())
                });
                self.open_params(Some(fx));
            }
            _ => {
                let fx = text("fx").parse::<FxId>().ok().filter(|fx| self.monitor_slot(*fx).is_some());
                let Some(fx) = fx else {
                    self.message = format!("no monitor fx {}", text("fx"));
                    return;
                };
                let action = if id == "monitor.remove_fx" { "fx.remove" } else { "fx.toggle_bypass" };
                self.monitor_fx_action(action, &serde_json::json!({ "fx": fx.to_string() }));
            }
        }
    }

    /// Does an `fx.*` action that names a monitor fx on the monitor chain; false when it
    /// names none, and the session should do it.
    pub(crate) fn monitor_fx_action(&mut self, id: &str, args: &Value) -> bool {
        if !id.starts_with("fx.") || self.machine.monitor_fx.is_empty() {
            return false;
        }
        let Some(fx) = args["fx"].as_str().and_then(|f| f.trim().parse::<FxId>().ok()) else { return false };
        if self.monitor_slot(fx).is_none() {
            return false;
        }
        let at = |chain: &[FxSlot]| chain.iter().position(|s| s.id == fx).expect("checked");
        match id {
            "fx.remove" => {
                self.change_monitor_fx(|chain| {
                    chain.remove(at(chain));
                    Ok(())
                });
                if self.mixer.open_fx == Some(fx) {
                    self.open_params(None);
                }
            }
            "fx.toggle_bypass" => self.change_monitor_fx(|chain| {
                let n = at(chain);
                chain[n].bypass = !chain[n].bypass;
                Ok(())
            }),
            "fx.move" => {
                let index = args["index"].as_f64().unwrap_or(-1.0);
                self.change_monitor_fx(|chain| {
                    let slot = chain.remove(at(chain));
                    let to = if index < 0.0 { chain.len() } else { (index as usize).min(chain.len()) };
                    chain.insert(to, slot);
                    Ok(())
                });
            }
            "fx.set_param" | "fx.set_params" => {
                let values = match id {
                    "fx.set_param" => {
                        vec![(
                            args["param"].as_str().unwrap_or("").trim().to_string(),
                            args["value"].as_f64().unwrap_or(f64::NAN),
                        )]
                    }
                    _ => {
                        let text = args["values"].as_str().unwrap_or("");
                        let pairs = text.split([' ', ',', ';']).filter(|p| !p.trim().is_empty());
                        let parsed: Option<Vec<(String, f64)>> = pairs
                            .map(|p| p.split_once('=').and_then(|(n, v)| Some((n.trim().to_string(), v.trim().parse().ok()?))))
                            .collect();
                        match parsed {
                            Some(values) => values,
                            None => {
                                self.message = format!("not name=value pairs: \"{text}\"");
                                return true;
                            }
                        }
                    }
                };
                self.change_monitor_fx(|chain| {
                    let n = at(chain);
                    set_params(&mut chain[n], &values)
                });
            }
            _ => self.message = "the monitor fx are this machine's: that is for a track's or the master's chain".into(),
        }
        true
    }

    /// What the palette offers for the monitor fx commands.
    pub(crate) fn monitor_fx_choices(&self, id: &str, param: &str) -> Option<Vec<Choice>> {
        match (id, param) {
            ("monitor.add_fx", "kind") => Some(BUILTINS.iter().map(|b| Choice::new(b.title, b.name)).collect()),
            ("monitor.remove_fx" | "monitor.toggle_fx_bypass", "fx") => {
                let title =
                    |s: &FxSlot| builtin(s.kind.name()).map_or_else(|| s.kind.name().to_string(), |b| b.title.to_string());
                Some(self.monitor_fx().iter().map(|s| Choice::new(title(s), s.id.to_string())).collect())
            }
            _ => None,
        }
    }
}

/// Sets built-in parameters by name, each held to its range, as `fx.set_params` does.
fn set_params(slot: &mut FxSlot, values: &[(String, f64)]) -> Result<(), String> {
    let FxKind::Builtin { name, params } = &mut slot.kind else { return Err("the monitor takes Moody's own fx only".into()) };
    let known = builtin(name).ok_or_else(|| format!("this Moody has no built-in “{name}”"))?;
    for (param, value) in values {
        if !value.is_finite() {
            return Err(format!("not a number for \"{param}\""));
        }
        let Some(desc) = known.param(param) else {
            let names: Vec<&str> = known.params.iter().map(|p| p.name).collect();
            return Err(format!("{} has the parameters {}, not \"{param}\"", known.title, names.join(", ")));
        };
        let value = value.clamp(desc.min, desc.max);
        params.insert(param.clone(), if desc.unit.stepped() { value.round() } else { value });
    }
    Ok(())
}
