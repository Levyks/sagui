# File browser

Build a file browser over the tree in `src/data.rs` (do not change that file). It
must work and look good from 560x420 to 1000x700.

- On the left, a tree of folders and files with an icon for each. Only "project"
  is open at first.
- Field "Find file" above the tree filters by name and shows the folders that lead
  to a match.
- On the right, details of the selected entry. For a file its name, its path such as
  "project/src/main.rs" and its size such as "4 KB". For a folder its name, its path
  and its number of direct children such as "3 items". Before a selection, the text
  "Select a file".
- The user can drag the divider between the two sides.
