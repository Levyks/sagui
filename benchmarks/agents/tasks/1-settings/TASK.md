# Settings page

Build a settings page. It must work and look good from 480x520 to 900x700.

- Title "Settings".
- Section "Appearance": a choice named "Theme" with System, Light and Dark as
  radio buttons or a segmented control (System at first), and a switch
  "Reduce motion" (off at first).
- Section "Notifications": a switch "Email notifications" (on at first) and a
  number field "Digest every (hours)", 8 at first, from 1 to 24. The field is
  disabled while email notifications are off.
- At the bottom, buttons "Discard" and "Save". Both are disabled while nothing
  differs from the last saved values, also when a change is undone by hand.
- "Save" keeps the values and shows the text "Saved" until the next change.
- "Discard" brings back the last saved values.
