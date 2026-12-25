#[derive(Clone, Debug, PartialEq)]
pub struct Contact {
    pub id: u32,
    pub name: &'static str,
    pub city: &'static str,
    pub age: u32,
}

pub fn contacts() -> Vec<Contact> {
    [
        ("Ada Lovelace", "London", 36),
        ("Alan Turing", "Manchester", 41),
        ("Barbara Liskov", "Boston", 85),
        ("Carlos Chagas", "Rio de Janeiro", 55),
        ("Dorothy Vaughan", "Hampton", 98),
        ("Edsger Dijkstra", "Nuenen", 72),
        ("Grace Hopper", "Arlington", 85),
        ("Johanna Döbereiner", "Seropédica", 75),
        ("Katherine Johnson", "Hampton", 101),
        ("Linus Pauling", "Portland", 93),
        ("Margaret Hamilton", "Boston", 9),
        ("Niklaus Wirth", "Zürich", 89),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (name, city, age))| Contact { id: i as u32 + 1, name, city, age })
    .collect()
}
