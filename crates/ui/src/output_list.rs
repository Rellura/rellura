// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! The list of outputs to choose from: the one of the system first, then every
//! device by name.

use player_engine_gst::AudioOutput;

use crate::text::Lang;

#[derive(Debug, Default)]
pub(crate) struct OutputList {
    present: Vec<AudioOutput>,
    /// `None` follows the system. Kept with its name while the device is gone.
    chosen: Option<AudioOutput>,
}

impl OutputList {
    /// Returns whether the list on screen has to change.
    pub fn update(&mut self, present: Vec<AudioOutput>) -> bool {
        let changed = self.present != present;
        self.present = present;
        changed
    }

    /// Chooses a row of [`OutputList::names`] and returns the key for the player.
    /// The outer `None` is a row that is not there, or a device that is gone.
    pub fn choose(&mut self, row: usize) -> Option<Option<String>> {
        self.chosen = match row.checked_sub(1) {
            None => None,
            Some(index) => Some(self.present.get(index)?.clone()),
        };
        Some(self.chosen.as_ref().map(|output| output.key.clone()))
    }

    pub fn names(&self, lang: Lang) -> Vec<String> {
        let mut names = vec![lang.system_output().to_owned()];
        names.extend(self.present.iter().map(|output| output.name.clone()));
        if let Some(gone) = self.gone() {
            names.push(lang.output_gone(&gone.name));
        }
        names
    }

    /// The row of the choice.
    pub fn row(&self) -> usize {
        let Some(chosen) = &self.chosen else {
            return 0;
        };
        let place = self.present.iter().position(|o| o.key == chosen.key);
        1 + place.unwrap_or(self.present.len())
    }

    fn gone(&self) -> Option<&AudioOutput> {
        let chosen = self.chosen.as_ref()?;
        let there = self.present.iter().any(|output| output.key == chosen.key);
        (!there).then_some(chosen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outputs(keys: &[&str]) -> Vec<AudioOutput> {
        keys.iter()
            .map(|key| AudioOutput {
                key: (*key).to_owned(),
                name: key.to_uppercase(),
            })
            .collect()
    }

    #[test]
    fn the_system_comes_first_and_a_row_leads_to_its_device() {
        let mut list = OutputList::default();
        assert!(list.update(outputs(&["pc", "usb"])));
        assert!(!list.update(outputs(&["pc", "usb"])));
        assert_eq!(list.names(Lang::En), ["System default", "PC", "USB"]);
        assert_eq!(list.row(), 0);
        assert_eq!(list.choose(2), Some(Some("usb".into())));
        assert_eq!(list.row(), 2);
        assert_eq!(list.choose(0), Some(None));
        assert_eq!(list.row(), 0);
    }

    #[test]
    fn a_chosen_device_that_is_gone_stays_in_the_list_and_keeps_the_choice() {
        let mut list = OutputList::default();
        list.update(outputs(&["pc", "usb"]));
        list.choose(2);
        list.update(outputs(&["pc"]));
        let gone = ["System default", "PC", "USB (not connected)"];
        assert_eq!(list.names(Lang::En), gone);
        assert_eq!(list.row(), 2);
        assert_eq!(list.choose(2), None, "nothing to choose there");
        assert_eq!(list.row(), 2);
        list.update(outputs(&["hdmi", "pc", "usb"]));
        assert_eq!(list.row(), 3);
    }
}
