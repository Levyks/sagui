# Contact list

Build a page around the contacts in `src/data.rs` (do not change that file). It
must work and look good from 520x420 to 1000x700.

- Title "Contacts".
- Field "Search" filters by name or city while typing, ignoring case.
- A table with the columns "Name", "City" and "Age". Clicking a heading sorts by
  it, ages as numbers. It fills the space that is left and scrolls.
- A count of the visible rows: "12 contacts", "1 contact".
- When nothing matches, the text "No contacts match" in place of the rows.
- Below the table, "Nobody selected", or "Selected: Ada Lovelace, London" once a
  row is clicked.
