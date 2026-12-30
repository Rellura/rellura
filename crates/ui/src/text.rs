// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Words that Rust puts on screen, in every language of the player.
//!
//! Text in the `.slint` files is English there and translated in
//! `lang/<code>/LC_MESSAGES/player-ui.po`. [`Lang::from_env`] decides for both.
//! Messages for the terminal stay English, so reports can be compared.

use std::env;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    De,
    En,
}

impl Lang {
    /// The language of the desktop session. English when it is not translated.
    #[must_use]
    pub fn from_env() -> Self {
        // In the order POSIX gives them. An empty one counts as unset.
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|name| env::var(name).ok())
            .find(|value| !value.is_empty());
        Self::from_locale(&locale.unwrap_or_default())
    }

    /// Reads a locale such as `de_AT.UTF-8`.
    fn from_locale(locale: &str) -> Self {
        match locale.split(['_', '.', '@', '-']).next() {
            Some("de") => Self::De,
            _ => Self::En,
        }
    }

    /// The name of the translation for Slint. English is the text in the files.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::De => "de",
            Self::En => "",
        }
    }

    /// `37 of 11,515 tracks`, or only the total when all are shown.
    #[must_use]
    pub fn count(self, shown: usize, total: usize) -> String {
        let (part, all) = (self.grouped(shown), self.grouped(total));
        match (self, shown, total) {
            (_, _, 0) => String::new(),
            (Self::De, 1, 1) => "1 Stück".to_owned(),
            (Self::En, 1, 1) => "1 track".to_owned(),
            (Self::De, ..) if shown == total => format!("{all} Stücke"),
            (Self::En, ..) if shown == total => format!("{all} tracks"),
            (Self::De, ..) => format!("{part} von {all} Stücken"),
            (Self::En, ..) => format!("{part} of {all} tracks"),
        }
    }

    /// `4 likely duplicates`
    #[must_use]
    pub(crate) fn duplicates(self, count: usize) -> String {
        let all = self.grouped(count);
        match self {
            // Without a track there is a sentence in the middle of the list.
            _ if count == 0 => String::new(),
            Self::De => format!("{all} vermutlich doppelt"),
            Self::En => format!("{all} likely duplicates"),
        }
    }

    /// `3 selected`, and how many of them a search hides.
    #[must_use]
    pub fn selected(self, count: usize, hidden: usize) -> String {
        let all = self.grouped(count);
        let part = self.grouped(hidden);
        match (self, hidden) {
            (Self::De, 0) => format!("{all} ausgewählt"),
            (Self::En, 0) => format!("{all} selected"),
            (Self::De, _) => format!("{all} ausgewählt, {part} davon ausgeblendet"),
            (Self::En, _) => format!("{all} selected, {part} of them hidden"),
        }
    }

    /// Thousands separated as usual in the language.
    fn grouped(self, number: usize) -> String {
        let separator = match self {
            Self::De => '.',
            Self::En => ',',
        };
        let digits = number.to_string();
        let mut text = String::new();
        for (index, digit) in digits.chars().enumerate() {
            if index > 0 && (digits.len() - index).is_multiple_of(3) {
                text.push(separator);
            }
            text.push(digit);
        }
        text
    }

    /// `44.1 kHz`
    pub(crate) fn sample_rate(self, hz: u32) -> String {
        let khz = f64::from(hz) / 1000.0;
        format!("{} kHz", self.decimal(khz.to_string()))
    }

    /// `34.5 MB`, in steps of a thousand like the file manager.
    pub(crate) fn file_size(self, bytes: u64) -> String {
        const KB: f64 = 1e3;
        const MB: f64 = 1e6;
        const GB: f64 = 1e9;
        let size = bytes as f64;
        // From the point where rounding would show 1000 of the smaller unit.
        let (value, unit) = match size {
            _ if size >= 999.95 * MB => (size / GB, "GB"),
            _ if size >= 999.95 * KB => (size / MB, "MB"),
            _ if size >= KB => (size / KB, "kB"),
            _ => return format!("{bytes} Byte"),
        };
        format!("{} {unit}", self.decimal(format!("{value:.1}")))
    }

    fn decimal(self, number: String) -> String {
        match self {
            Self::De => number.replace('.', ","),
            Self::En => number,
        }
    }

    /// The title of the folder dialog.
    pub(crate) fn add_folder(self) -> &'static str {
        match self {
            Self::De => "Ordner hinzufügen",
            Self::En => "Add a folder",
        }
    }

    pub(crate) fn folder_removed(self, tracks: usize) -> String {
        let count = self.grouped(tracks);
        match (self, tracks) {
            (Self::De, 1) => "Ordner entfernt, 1 Stück weniger".to_owned(),
            (Self::En, 1) => "Folder removed, 1 track fewer".to_owned(),
            (Self::De, _) => format!("Ordner entfernt, {count} Stücke weniger"),
            (Self::En, _) => format!("Folder removed, {count} tracks fewer"),
        }
    }

    pub(crate) fn no_folder_yet(self) -> &'static str {
        match self {
            Self::De => "Noch kein Ordner, Taste o fügt einen hinzu",
            Self::En => "No folder yet, press o to add one",
        }
    }

    /// Without the dialog of the desktop, the terminal still works.
    pub(crate) fn no_folder_dialog(self, error: &str) -> String {
        match self {
            Self::De => {
                format!("Kein Ordnerdialog. Im Terminal: rellura scan ~/Musik ({error})")
            }
            Self::En => format!("No folder dialog. In a terminal: rellura scan ~/Music ({error})"),
        }
    }

    pub(crate) fn no_music_in(self, folder: &str) -> String {
        match self {
            Self::De => format!("Keine Musik gefunden in {folder}"),
            Self::En => format!("No music found in {folder}"),
        }
    }

    pub(crate) fn scan_failed(self, error: &str) -> String {
        match self {
            Self::De => format!("Fehler: {error}"),
            Self::En => format!("Error: {error}"),
        }
    }

    pub(crate) fn scan_progress(self, done: usize, total: usize) -> String {
        match self {
            Self::De => format!("liest {done} / {total}"),
            Self::En => format!("reading {done} / {total}"),
        }
    }

    pub(crate) fn scan_result(self, read: usize, removed: usize) -> String {
        match self {
            Self::De => format!("{read} gelesen, {removed} entfernt"),
            Self::En => format!("{read} read, {removed} removed"),
        }
    }

    pub(crate) fn scan_problems(self, count: usize, first: &str) -> String {
        match (self, count) {
            (Self::De, 1) => format!("1 Problem: {first}"),
            (Self::En, 1) => format!("1 problem: {first}"),
            (Self::De, _) => format!("{count} Probleme, zuerst {first}"),
            (Self::En, _) => format!("{count} problems, first {first}"),
        }
    }

    pub(crate) fn setting_not_saved(self, error: &str) -> String {
        match self {
            Self::De => format!("Einstellung nicht gespeichert: {error}"),
            Self::En => format!("Setting not saved: {error}"),
        }
    }

    #[must_use]
    pub fn output_lost(self, output: &str) -> String {
        match self {
            Self::De => format!("Pausiert, Tonausgabe getrennt: {output}"),
            Self::En => format!("Paused, output disconnected: {output}"),
        }
    }

    pub(crate) fn system_output(self) -> &'static str {
        match self {
            Self::De => "Standard des Systems",
            Self::En => "System default",
        }
    }

    pub(crate) fn output_gone(self, output: &str) -> String {
        match self {
            Self::De => format!("{output} (nicht verbunden)"),
            Self::En => format!("{output} (not connected)"),
        }
    }

    /// `name` is how GStreamer calls it, such as `audio/x-midi-event decoder`.
    pub(crate) fn missing_decoder(self, name: &str) -> String {
        // MIDI holds notes, not sound, so the plugin alone is not enough.
        let midi = name.contains("midi");
        match self {
            Self::De if midi => {
                "MIDI braucht das FluidSynth-Plugin für GStreamer und einen Soundfont".to_owned()
            }
            Self::En if midi => {
                "MIDI needs the FluidSynth plugin for GStreamer and a sound font".to_owned()
            }
            Self::De => format!("GStreamer fehlt ein Plugin: {name}"),
            Self::En => format!("GStreamer lacks a plugin: {name}"),
        }
    }

    /// The packages have different names, so the plugin is named instead.
    pub(crate) fn output_lost_without_plugin(self, output: &str) -> String {
        let lost = self.output_lost(output);
        match self {
            Self::De => {
                format!("{lost}. Von selbst weiter nur mit dem PipeWire-Plugin für GStreamer.")
            }
            Self::En => {
                format!("{lost}. Resumes by itself only with the PipeWire plugin for GStreamer.")
            }
        }
    }

    pub(crate) fn output_elsewhere(self, output: &str) -> String {
        match self {
            Self::De => {
                format!("Pausiert: Das System spielt auf „{output}“. Leertaste spielt dort weiter.")
            }
            Self::En => {
                format!("Paused: the system plays on “{output}”. Press space to continue there.")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    #[test]
    fn the_locale_picks_the_language_and_english_is_the_fallback() {
        for german in ["de", "de_DE.UTF-8", "de_AT@euro", "de-CH"] {
            assert_eq!(Lang::from_locale(german), Lang::De, "{german}");
        }
        for other in ["", "C", "en_US.UTF-8", "fr_FR.UTF-8", "den_CA"] {
            assert_eq!(Lang::from_locale(other), Lang::En, "{other}");
        }
    }

    #[test]
    fn the_count_names_both_numbers_only_when_filtered() {
        assert_eq!(Lang::De.count(0, 0), "");
        assert_eq!(Lang::De.count(1, 1), "1 Stück");
        assert_eq!(Lang::De.count(11_515, 11_515), "11.515 Stücke");
        assert_eq!(Lang::De.count(0, 1_234_567), "0 von 1.234.567 Stücken");
        assert_eq!(Lang::En.count(1, 1), "1 track");
        assert_eq!(Lang::En.count(37, 11_515), "37 of 11,515 tracks");
    }

    #[test]
    fn sizes_and_rates_are_short_and_use_the_comma_of_the_language() {
        assert_eq!(Lang::En.sample_rate(44_100), "44.1 kHz");
        assert_eq!(Lang::De.sample_rate(44_100), "44,1 kHz");
        assert_eq!(Lang::En.sample_rate(48_000), "48 kHz");
        assert_eq!(Lang::En.file_size(12), "12 Byte");
        assert_eq!(Lang::En.file_size(2_048), "2.0 kB");
        assert_eq!(Lang::De.file_size(34_512_345), "34,5 MB");
        assert_eq!(Lang::En.file_size(999_999), "1.0 MB");
        assert_eq!(Lang::En.file_size(1_200_000_000), "1.2 GB");
    }

    #[test]
    fn the_selection_names_hidden_tracks_only_when_there_are_some() {
        assert_eq!(Lang::En.selected(3, 0), "3 selected");
        assert_eq!(
            Lang::En.selected(1_200, 2),
            "1,200 selected, 2 of them hidden"
        );
        assert_eq!(
            Lang::De.selected(3, 1),
            "3 ausgewählt, 1 davon ausgeblendet"
        );
    }

    /// The literals after `start` in `text`, up to the closing quote.
    fn literals(text: &str, start: &str) -> BTreeSet<String> {
        text.split(start)
            .skip(1)
            .filter_map(|rest| rest.split_once('"'))
            .map(|(literal, _)| literal.to_owned())
            .filter(|literal| !literal.is_empty())
            .collect()
    }

    /// Slint shows a missing translation in English without a word about it.
    #[test]
    fn every_text_of_the_window_is_translated_and_none_is_left_over() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut used = BTreeSet::new();
        for entry in fs::read_dir(root.join("ui")).unwrap() {
            let path = entry.unwrap().path();
            if path
                .extension()
                .is_some_and(|extension| extension == "slint")
            {
                used.extend(literals(&fs::read_to_string(path).unwrap(), "@tr(\""));
            }
        }
        let catalog = fs::read_to_string(root.join("lang/de/LC_MESSAGES/player-ui.po")).unwrap();
        assert!(!used.is_empty());
        assert_eq!(used, literals(&catalog, "\nmsgid \""));
        let (_, entries) = catalog.split_once("\n\n").unwrap();
        assert!(!entries.contains("msgstr \"\""), "an entry is empty");
    }
}
