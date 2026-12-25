//! A wildlife survey log: filters, a sortable table, details with a chart, and
//! a form. Everything is kept in one signal.
use sagui::{icons, prelude::*, widget_prelude as widget};

#[derive(Clone, Copy, PartialEq)]
struct Species {
    name: &'static str,
    latin: &'static str,
}

const SPECIES: [Species; 10] = [
    Species { name: "Common marmoset", latin: "Callithrix jacchus" },
    Species { name: "Golden lion tamarin", latin: "Leontopithecus rosalia" },
    Species { name: "Brown-throated sloth", latin: "Bradypus variegatus" },
    Species { name: "South American coati", latin: "Nasua nasua" },
    Species { name: "Red-breasted toucan", latin: "Ramphastos dicolorus" },
    Species { name: "Green-headed tanager", latin: "Tangara seledon" },
    Species { name: "Saffron toucanet", latin: "Pteroglossus bailloni" },
    Species { name: "Black jacobin", latin: "Florisuga fusca" },
    Species { name: "Blue manakin", latin: "Chiroxiphia caudata" },
    Species { name: "Pumpkin toadlet", latin: "Brachycephalus ephippium" },
];
const SITES: [&str; 4] = ["Canopy tower", "Old orchard", "Ridge trail", "River station"];
const PEOPLE: [&str; 4] = ["Davi Nunes", "Inês Prado", "Marina Lopes", "Téo Ribeiro"];
const HOW: [&str; 4] = ["All", "Seen", "Heard", "Camera"];

#[derive(Clone)]
struct Sighting {
    id: u32,
    species: usize,
    date: SimpleDate,
    site: &'static str,
    by: &'static str,
    how: &'static str,
    count: u32,
    confirmed: bool,
}

impl Sighting {
    fn species(&self) -> Species {
        SPECIES[self.species]
    }
}

/// A season of made-up notes, the same every time.
fn season() -> Vec<Sighting> {
    let mut seed = 7u32;
    let mut next = move |below: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) % below
    };
    (1..=480)
        .map(|id| {
            let species = next(10).min(next(10)) as usize;
            Sighting {
                id,
                species,
                date: SimpleDate::new(2026, 12, 18)
                    .add_days(-i64::from((480 - id) * 3 / 4)),
                site: SITES[next(4) as usize],
                by: PEOPLE[next(4) as usize],
                how: HOW[1 + next(3) as usize],
                count: 1 + next(if species == 0 { 9 } else { 4 }),
                confirmed: next(5) > 0,
            }
        })
        .rev()
        .collect()
}

#[derive(Clone, Copy)]
struct Notes {
    all: Signal<Vec<Sighting>>,
    open: Signal<Option<u32>>,
    search: Signal<String>,
    sites: Signal<Vec<&'static str>>,
    how: Signal<&'static str>,
    dates: Signal<Option<(SimpleDate, SimpleDate)>>,
    adding: Signal<bool>,
    messages: Toasts,
}

pub fn view() -> impl View {
    let notes = Notes {
        all: signal(season()),
        open: signal(Some(478)),
        search: signal(String::new()),
        sites: signal(Vec::new()),
        how: signal("All"),
        dates: signal(None),
        adding: signal(false),
        messages: toasts(),
    };
    toast_host(
        notes.messages,
        responsive(move |size| {
            let wide = Memo::new(move || size.get().width >= 860.0);
            let roomy = Memo::new(move || size.get().width >= 480.0);
            col![
                header(notes, roomy),
                filters(notes),
                row![
                    sightings(notes).flex(1),
                    show(
                        move || wide.get() && notes.open.with(Option::is_some),
                        switch(notes.open, move |id| details(notes, *id).boxed())
                            .width(272),
                    ),
                ]
                .gap(20)
                .stretch()
                .flex(1),
                dialog(notes.adding, move || add_form(notes))
                    .title("Add a sighting")
                    .width(400.0),
            ]
            .gap(16)
            .padding(20)
        }),
    )
}

fn header(notes: Notes, roomy: Memo<bool>) -> impl View {
    let shown = Memo::new(move || {
        notes.all.with(|all| all.iter().filter(|s| matches(notes, s)).count())
    });
    row![
        text("Field notes").title(),
        show(roomy, text(move || format!("{} sightings", shown.get())).muted()),
        spacer(),
        button("Add sighting")
            .primary()
            .icon(icons::PLUS)
            .on_click(move || notes.adding.set(true)),
    ]
    .gap(12)
    .align(Alignment::Center)
}

fn filters(notes: Notes) -> impl View {
    wrap_panel((
        text_input(notes.search)
            .placeholder("Species or observer")
            .accessible_label("Search")
            .icon(icons::SEARCH)
            .clearable(true)
            .width(210),
        select_of(signal(SITES.to_vec()))
            .selected_many(notes.sites)
            .placeholder("Every site")
            .accessible_label("Site")
            .clearable()
            .width(190),
        date_range_picker(notes.dates)
            .placeholder("Any date")
            .accessible_label("Dates")
            .clearable(),
        segmented(HOW, notes.how).label(|how| how),
    ))
    .gap(8)
}

fn matches(notes: Notes, s: &Sighting) -> bool {
    let search = notes.search.with(|q| q.trim().to_lowercase());
    let has = |text: &str| text.to_lowercase().contains(&search);
    (search.is_empty() || has(s.species().name) || has(s.species().latin) || has(s.by))
        && notes.sites.with(|sites| sites.is_empty() || sites.contains(&s.site))
        && (notes.how.get() == "All" || notes.how.get() == s.how)
        && notes.dates.get().is_none_or(|(from, to)| (from..=to).contains(&s.date))
}

fn status(confirmed: bool) -> (&'static str, BadgeTone) {
    if confirmed {
        ("Confirmed", BadgeTone::Success)
    } else {
        ("To review", BadgeTone::Warning)
    }
}

fn sightings(notes: Notes) -> impl View {
    table(notes.all, |s| s.id)
        .columns([
            Column::text("Species", |s: &Sighting| s.species().name)
                .flex(3)
                .min_width(150),
            Column::date("Date", |s: &Sighting| s.date).width(104),
            Column::text("Site", |s: &Sighting| s.site).flex(2).min_width(104),
            Column::text("Observer", |s: &Sighting| s.by).flex(2).min_width(104),
            Column::number("Count", |s: &Sighting| f64::from(s.count)).width(76),
            Column::view("Status", |row: Row<Sighting>| {
                let now = move || status(row.with(|s| s.confirmed));
                badge(move || now().0.to_owned()).tone(move || now().1)
            })
            .as_text(|s| status(s.confirmed).0.into())
            .sort_key(|s| s.confirmed)
            .width(108),
        ])
        .filter(move |s| matches(notes, s))
        .selected(notes.open)
        .row_menu(move |s| {
            let id = s.id;
            vec![
                MenuItem::action("Confirm", move |_| confirm(notes, id))
                    .icon(icons::CHECK)
                    .enabled(!s.confirmed),
                MenuItem::separator(),
                MenuItem::action("Delete", move |_| delete(notes, id))
                    .icon(icons::TRASH_2)
                    .danger(),
            ]
        })
        .configurable_columns()
        .copyable()
        .empty(move || {
            empty_state("Nothing matches")
                .icon(icons::SEARCH)
                .description("Try another species, or a longer period.")
                .action(button("Clear filters").on_click(move || {
                    notes.search.set(String::new());
                    notes.sites.set(Vec::new());
                    notes.how.set("All");
                    notes.dates.set(None);
                }))
        })
        .accessible_label("Sightings")
}

fn details(notes: Notes, id: Option<u32>) -> impl View + use<> {
    let find =
        move || notes.all.with(|all| all.iter().find(|s| Some(s.id) == id).cloned());
    let Some(s) = find() else { return col![].boxed() };
    let species = s.species;
    let months = Memo::new(move || {
        notes.all.with(|all| {
            let mut months = [0u32; 12];
            for s in all.iter().filter(|s| s.species == species) {
                months[usize::from(s.date.month) - 1] += s.count;
            }
            months.to_vec()
        })
    });
    let fact = |name: &'static str, value: String| {
        row![text(name).muted().width(84), text(value).wrap().flex(1)]
    };
    let confirmed = move || find().is_some_and(|s| s.confirmed);
    card(
        col![
            col![text(s.species().name).heading(), text(s.species().latin).muted(),]
                .gap(2),
            col![
                fact("Date", s.date.format_iso()),
                fact("Site", s.site.into()),
                fact("Observer", s.by.into()),
                fact("Method", s.how.into()),
                fact("Count", s.count.to_string()),
            ]
            .gap(6),
            col![
                text("This year, by month").caption().muted(),
                custom_paint(230.0, 92.0, move |cx, area| bars(cx, area, &months.get())),
            ]
            .gap(6),
            row![
                button("Confirm")
                    .icon(icons::CHECK)
                    .enabled(move || !confirmed())
                    .on_click(move || confirm(notes, s.id)),
                button("Delete").quiet().on_click(move || delete(notes, s.id)),
            ]
            .gap(8),
        ]
        .gap(18),
    )
    .boxed()
}

fn bars(cx: &mut widget::PaintCx<'_>, area: Rect, months: &[u32]) {
    let theme = *cx.theme();
    let most = f64::from(*months.iter().max().unwrap_or(&1)).max(1.0);
    let step = area.width() / 12.0;
    for (i, count) in months.iter().enumerate() {
        let x = area.x0 + step * i as f64;
        let height = (f64::from(*count) / most * (area.height() - 20.0)).max(1.0);
        let base = area.y1 - 18.0;
        cx.fill_rounded_rect(
            widget::RoundedRect::from_rect(
                Rect::new(x + 2.0, base - height, x + step - 2.0, base),
                2.0,
            ),
            if *count > 0 { theme.colors.accent } else { theme.colors.track },
        );
        let name = &"JFMAMJJASOND"[i..=i];
        cx.draw_text(
            name,
            Point::new(x + step / 2.0 - 3.5, base + 4.0),
            10.0,
            theme.colors.muted,
        );
    }
}

fn confirm(notes: Notes, id: u32) {
    set_confirmed(notes, id, true);
    notes
        .messages
        .success("Sighting confirmed")
        .action("Undo", move || set_confirmed(notes, id, false));
}

fn set_confirmed(notes: Notes, id: u32, confirmed: bool) {
    notes.all.update(|all| {
        if let Some(s) = all.iter_mut().find(|s| s.id == id) {
            s.confirmed = confirmed;
        }
    });
}

fn delete(notes: Notes, id: u32) {
    let mut gone = None;
    notes.all.update(|all| {
        if let Some(at) = all.iter().position(|s| s.id == id) {
            gone = Some((at, all.remove(at)));
        }
    });
    notes.messages.show("Sighting deleted").action("Undo", move || {
        if let Some((at, sighting)) = gone.take() {
            notes.all.update(|all| all.insert(at.min(all.len()), sighting));
        }
    });
}

fn add_form(notes: Notes) -> impl View {
    let species = signal(None::<&'static str>);
    let site = signal(None::<&'static str>);
    let date = signal(SimpleDate::new(2026, 12, 18));
    let count = signal(1u32);
    form![
        select_of(signal(SPECIES.map(|s| s.name).to_vec()))
            .field_label("Species")
            .placeholder("Type to search")
            .search()
            .required()
            .selected(species),
        row![
            select_of(signal(SITES.to_vec()))
                .field_label("Site")
                .required()
                .selected(site)
                .flex(3),
            number_input(count).label("Count").range(1, 500).flex(2),
        ]
        .gap(12),
        date_picker(date).label("Date"),
        dialog_buttons((
            button("Cancel").on_click(move || notes.adding.set(false)),
            submit_button("Add"),
        )),
    ]
    .gap(14)
    .on_submit(move || {
        let (Some(species), Some(site)) = (species.get(), site.get()) else { return };
        let id = notes.all.with(|all| all.iter().map(|s| s.id).max().unwrap_or(0)) + 1;
        notes.all.update(|all| {
            all.insert(
                0,
                Sighting {
                    id,
                    species: SPECIES.iter().position(|s| s.name == species).unwrap_or(0),
                    date: date.get(),
                    site,
                    by: "Marina Lopes",
                    how: "Seen",
                    count: count.get(),
                    confirmed: false,
                },
            );
        });
        notes.adding.set(false);
        notes.open.set(Some(id));
        notes.messages.success("Sighting added");
    })
}
