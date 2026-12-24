# Delete with confirmation and undo

Build a page with a list of projects: Atlas, Borealis, Comet and Delta. It must
work and look good from 400x420 to 800x600.

- Title "Projects" and a button "Delete" that is disabled until a project is
  selected.
- "Delete" opens a dialog titled "Delete project?" with the text
  "Atlas will be removed for good." and the buttons "Cancel" and "Delete project".
- Escape and "Cancel" close it and change nothing.
- "Delete project" closes it, removes the project and shows the notification
  "Atlas deleted" with an action "Undo".
- "Undo" puts the project back where it was in the list.
- When no project is left, the text "No projects".
