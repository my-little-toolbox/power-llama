//! The page of the preferences with the effects applied to the sound. It is only there with a plugin that has some.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::{self, ScrollArea, Slider};

use super::App;
use super::command::Command;
use super::window::{self, Look};
use crate::audio::effects::{Effect, Layout, Stopped, Trouble, Wanted};
use crate::config::Applied;
use crate::plugins::package::{Kind, Plugin};
use crate::sources::{self, Texts};

/// Height of the list.
const LIST: f32 = 90.0;
/// Of the names of the parameters.
const LABELS: f32 = 130.0;

/// An effect of a plugin in use.
pub(super) struct Known {
    plugin: Arc<Plugin>,
    /// Its place in the plugin.
    number: usize,
    effect: Effect,
    texts: Arc<Texts>,
}

impl Known {
    fn is(&self, applied: &Applied) -> bool {
        self.effect.id == applied.effect && self.plugin.description.id == applied.plugin
    }

    fn name(&self) -> &str {
        let id = &self.effect.id;
        self.texts.get(id).unwrap_or(id)
    }

    fn off(&self) -> Applied {
        Applied {
            plugin: self.plugin.description.id.clone(),
            effect: self.effect.id.clone(),
            on: false,
            values: BTreeMap::new(),
        }
    }

    fn wanted(&self, applied: &Applied) -> Wanted {
        let parameters = self.effect.parameters.iter();
        let value = |id: &String| applied.values.get(id).copied();
        Wanted {
            plugin: self.plugin.clone(),
            effect: self.number as u32,
            values: parameters.map(|p| p.checked(value(&p.id))).collect(),
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    row: usize,
    reveal: bool,
}

impl App {
    /// After a change of the plugins or of the language.
    pub(super) fn read_sound_effects(&mut self) {
        let code = self.i18n.code();
        self.sound_effects.clear();
        for plugin in self.plugins_in_use() {
            if plugin.description.kind != Kind::Effects {
                continue;
            }
            let texts = Arc::new(sources::texts(&plugin, &code));
            let effects = Layout::read(&plugin).effects.into_iter().enumerate();
            self.sound_effects
                .extend(effects.map(|(number, effect)| Known {
                    plugin: plugin.clone(),
                    number,
                    effect,
                    texts: texts.clone(),
                }));
        }
        self.apply_sound_effects();
    }

    pub(super) fn set_sound_effects(&mut self, effects: Vec<Applied>) {
        self.config.effects = effects;
        self.apply_sound_effects();
    }

    fn known_effect(&self, applied: &Applied) -> Option<&Known> {
        self.sound_effects.iter().find(|known| known.is(applied))
    }

    fn apply_sound_effects(&self) {
        let applied = self.config.effects.iter().filter(|applied| applied.on);
        let wanted =
            applied.filter_map(|applied| Some(self.known_effect(applied)?.wanted(applied)));
        self.engine.set_effects(wanted.collect());
    }

    /// Turned off, for it not to fail again with each file.
    pub(super) fn effect_stopped(&mut self, stopped: &Stopped) {
        let known = self.sound_effects.iter().find(|known| {
            known.plugin.description.id == stopped.plugin && known.number == stopped.effect as usize
        });
        let Some(known) = known else {
            return;
        };
        let name = known.name().to_owned();
        for applied in &mut self.config.effects {
            if known.is(applied) {
                applied.on = false;
            }
        }
        let text = match &stopped.trouble {
            Trouble::Slow => self.i18n.format("display-effect-slow", &[("name", &name)]),
            Trouble::Failed(error) => {
                let values = [("name", &*name), ("error", error)];
                self.i18n.format("display-effect-failed", &values)
            }
        };
        self.show(text);
    }

    /// Those of the settings in their order, even those whose plugin is not there, then the new ones.
    fn all_effects(&self) -> Vec<Applied> {
        let mut all = self.config.effects.clone();
        for known in &self.sound_effects {
            if !all.iter().any(|applied| known.is(applied)) {
                all.push(known.off());
            }
        }
        all
    }

    pub(super) fn effects_page(
        &self,
        ui: &mut egui::Ui,
        look: &Look,
        state: &mut State,
        commands: &mut Vec<Command>,
    ) {
        let mut all = self.all_effects();
        // Their places in `all`.
        let mut shown = Vec::new();
        for (i, applied) in all.iter().enumerate() {
            if let Some(known) = self.known_effect(applied) {
                shown.push((i, known));
            }
        }
        state.row = state.row.min(shown.len().saturating_sub(1));
        let mut place = ui.available_rect_before_wrap();
        place.max.y = place.min.y + LIST;
        let line = |row: usize| {
            let (i, known) = shown[row];
            let key = if all[i].on {
                "display-on"
            } else {
                "display-off"
            };
            (known.name().to_owned(), self.i18n.text(key))
        };
        let reveal = &mut state.reveal;
        let clicked = ui.push_id("effects", |ui| {
            look.detailed_list(ui, place, shown.len(), state.row, reveal, line)
        });
        let mut changed = false;
        if let Some((row, twice)) = clicked.inner {
            state.row = row;
            if twice {
                let (i, _) = shown[row];
                all[i].on = !all[i].on;
                changed = true;
            }
        }
        let Some(&(i, known)) = shown.get(state.row) else {
            return;
        };
        ui.horizontal(|ui| {
            let name = self.i18n.text("prefs-effect-on");
            changed |= ui.checkbox(&mut all[i].on, name).changed();
            // The sound goes through them from the top to the bottom.
            for (key, row) in [
                ("prefs-effect-up", state.row.checked_sub(1)),
                ("prefs-effect-down", Some(state.row + 1)),
            ] {
                let other = row.and_then(|row| Some((row, shown.get(row)?.0)));
                ui.add_enabled_ui(other.is_some(), |ui| {
                    if look.button(ui, &self.i18n.text(key))
                        && let Some((row, other)) = other
                    {
                        all.swap(i, other);
                        state.row = row;
                        state.reveal = true;
                        changed = true;
                    }
                });
            }
        });
        if !changed {
            changed = self.effect_parameters(ui, look, known, &mut all[i]);
        }
        if changed {
            commands.push(Command::SetSoundEffects(all));
        }
    }

    /// Returns whether one changed.
    fn effect_parameters(
        &self,
        ui: &mut egui::Ui,
        look: &Look,
        known: &Known,
        applied: &mut Applied,
    ) -> bool {
        let before = applied.values.clone();
        let rest = ui.available_rect_before_wrap();
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rest));
        let scroll = ScrollArea::vertical().id_salt(&known.effect.id);
        scroll.auto_shrink(false).show(&mut inside, |ui| {
            let name = |id: &str| {
                let name = known.texts.get(&format!("{}-{id}", known.effect.id));
                name.unwrap_or(id).to_owned()
            };
            let parameters = &known.effect.parameters;
            let labels = window::widest(ui, parameters.iter().map(|one| name(&one.id)));
            for parameter in parameters {
                let id = &parameter.id;
                ui.horizontal(|ui| {
                    let height = ui.spacing().interact_size.y;
                    window::cell(ui, labels.max(LABELS), height, &name(id));
                    let mut value = parameter.checked(applied.values.get(id).copied());
                    let slider = Slider::new(&mut value, parameter.min..=parameter.max)
                        .step_by(f64::from(parameter.step))
                        .show_value(false);
                    if ui.add(slider).changed() {
                        applied.values.insert(id.clone(), value);
                    }
                    let decimals = if parameter.step < 1.0 { 1 } else { 0 };
                    ui.label(format!("{value:.decimals$} {}", parameter.unit));
                });
            }
            if !known.effect.parameters.is_empty()
                && look.button(ui, &self.i18n.text("prefs-effect-reset"))
            {
                applied.values.clear();
            }
        });
        ui.expand_to_include_x(inside.min_rect().right());
        applied.values != before
    }
}
