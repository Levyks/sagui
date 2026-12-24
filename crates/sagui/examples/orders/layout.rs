//! What is remembered between runs: the table layout and the appearance, as
//! `key=value` lines. Only `std`.

use sagui::prelude::*;
use sagui::widgets::Sort;
use std::path::PathBuf;

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [(Appearance, &str); 3] = [
        (Self::System, "System"),
        (Self::Light, "Light"),
        (Self::Dark, "Dark"),
    ];
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Spacing {
    Compact,
    #[default]
    Comfortable,
    Touch,
}

impl Spacing {
    pub const ALL: [(Spacing, &str, Density); 3] = [
        (Self::Compact, "Compact", Density::Compact),
        (Self::Comfortable, "Comfortable", Density::Comfortable),
        (Self::Touch, "Touch", Density::Touch),
    ];
}

#[derive(Clone, Copy)]
pub struct Prefs {
    pub appearance: RwSignal<Appearance>,
    pub spacing: RwSignal<Spacing>,
}

impl Prefs {
    pub fn theme(self) -> Theme {
        let density = Spacing::ALL
            .iter()
            .find(|s| s.0 == self.spacing.get())
            .map_or(Density::Comfortable, |s| s.2);
        let theme = Theme::indigo().density(density);
        // An application cannot ask sagui what the system looks like while it
        // runs, so "System" is light here.
        match self.appearance.get() {
            Appearance::Dark => theme.dark(),
            Appearance::System | Appearance::Light => theme.light(),
        }
    }
}

/// The saved file, read once at start.
#[derive(Clone, Default)]
pub struct Store {
    path: Option<PathBuf>,
    saved: String,
}

impl Store {
    pub fn open(path: PathBuf) -> Self {
        let saved = std::fs::read_to_string(&path).unwrap_or_default();
        Self {
            path: Some(path),
            saved,
        }
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.saved
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
    }

    /// The saved appearance, as signals. Call while the root view is built.
    pub fn prefs(&self) -> Prefs {
        let find = |key, names: &[&str]| {
            self.get(key)
                .and_then(|saved| names.iter().position(|n| *n == saved))
        };
        let appearance = find("appearance", &Appearance::ALL.map(|a| a.1))
            .map_or(Appearance::default(), |i| Appearance::ALL[i].0);
        let spacing = find("spacing", &Spacing::ALL.map(|s| s.1))
            .map_or(Spacing::default(), |i| Spacing::ALL[i].0);
        Prefs {
            appearance: signal(appearance),
            spacing: signal(spacing),
        }
    }

    /// Puts the saved layout into `table`. Without one, newest orders first.
    pub fn restore(&self, table: TableState) {
        let list = |key| {
            self.get(key)
                .unwrap_or("")
                .split(',')
                .filter(|s| !s.is_empty())
        };
        match self.get("sort") {
            Some(_) => table.set_sort(
                list("sort")
                    .filter_map(|s| s.split_once(':'))
                    .map(|(column, way)| Sort {
                        column: column.into(),
                        descending: way == "desc",
                    })
                    .collect(),
            ),
            None => table.set_sort(vec![Sort {
                column: "date".into(),
                descending: true,
            }]),
        }
        table.set_order(list("order").map(String::from).collect());
        if self.get("hidden").is_some() {
            table.set_hidden(list("hidden").map(String::from).collect());
        }
        for (column, width) in list("widths").filter_map(|w| w.split_once(':')) {
            if let Ok(width) = width.parse() {
                table.set_width(column, width);
            }
        }
    }

    /// Writes the file again whenever something it holds changes.
    pub fn keep(&self, prefs: Prefs, table: TableState) {
        let Some(path) = self.path.clone() else {
            return;
        };
        Effect::new(move || {
            let sort: Vec<String> = table
                .sort()
                .iter()
                .map(|s| {
                    let way = if s.descending { "desc" } else { "asc" };
                    format!("{}:{way}", s.column)
                })
                .collect();
            let widths: Vec<String> = table
                .widths()
                .iter()
                .map(|(column, width)| format!("{column}:{width}"))
                .collect();
            let appearance = Appearance::ALL
                .iter()
                .find(|a| a.0 == prefs.appearance.get());
            let spacing = Spacing::ALL.iter().find(|s| s.0 == prefs.spacing.get());
            let text = format!(
                "appearance={}\nspacing={}\nsort={}\norder={}\nhidden={}\nwidths={}\n",
                appearance.map_or("", |a| a.1),
                spacing.map_or("", |s| s.1),
                sort.join(","),
                table.order().join(","),
                table.hidden().join(","),
                widths.join(","),
            );
            if let Err(error) = std::fs::write(&path, text) {
                eprintln!("Could not save the layout to {}: {error}", path.display());
            }
        });
    }
}
