# Fix a broken layout

`src/lib.rs` has a page that looks fine in a very large window. At 360x480 things
stick out, are cut off or cannot be reached. Fix it so that it works and looks
good from 360x480 to 800x600.

- Keep all texts, buttons and rows, and what they do.
- The description must be readable in full.
- All three buttons must be reachable without scrolling the page sideways.
- The user can scroll the list of steps on its own. Title, description and buttons stay in view.
- The status at the end of a step row stays at the right edge and is never cut off.
  A step's name may end in "..." when there is no room.
