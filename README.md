# sagui benchmark programs

Finished Windows x64 programs to measure sagui 0.4, 0.5 (not released yet) and other
Rust GUI frameworks on another PC. Nothing has to be built. This is a temporary branch
and shares no history with the others.

    powershell -ExecutionPolicy Bypass -File measure.ps1 -Smoke   # quick round first
    powershell -ExecutionPolicy Bypass -File measure.ps1          # the measurement

Leave the PC alone meanwhile: windows open and close, and other work changes the numbers.
A laptop must be plugged in. The result is `results/<time>/report.txt`.

- `bin/app-*`: one page with the usual widgets. `bin/counter-*`: a counter.
  `-040` and `-050` are versions of sagui; `-nogpu` in the results is the same
  program told to draw without the graphics card.
- `bin/render-*`: milliseconds a picture takes with GDI, Direct2D (`d2d`, processor
  time only) and the software renderer (`sw`).
- `reference/`: the same measurement on a PC with an AMD Radeon RX 7600.

Other frameworks: egui, iced, Slint, Floem, Vizia and GPUI, each under its own license.
sagui: https://github.com/Levyks/sagui
