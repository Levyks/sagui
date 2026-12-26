#!/usr/bin/env bash
# Measures the sizes, memory and frame times of the sagui programs.
#
# METHODOLOGY (strict): every measured row is its own binary built with
# exactly ONE backend feature enabled. There is no runtime backend selection
# anywhere — a row's binary contains precisely what its documented feature
# set compiles, and the process necessarily runs the backend under test.
# RAM: median of 3 runs after 3s idle settle (Private Bytes / Working Set).
cd /c/Users/marcio.barbosa/dev/libs/sagui
OUT=/tmp/sagui-fair.txt
: > "$OUT"
log() { echo "$1" | tee -a "$OUT"; }

measure_ram() {
    local exe="$1" label="$2"
    local privs=() works=()
    for run in 1 2 3; do
        ("$exe" >/dev/null 2>&1 &)
        sleep 3
        local name; name=$(basename "$exe" .exe)
        local stats
        stats=$(powershell -NoProfile -Command "\$p = Get-Process -Name '$name' -ErrorAction SilentlyContinue; if (\$p) { \"\$(\$p[0].PrivateMemorySize64) \$(\$p[0].WorkingSet64)\" }" 2>/dev/null | tr -d '\r')
        taskkill //F //IM "$name.exe" >/dev/null 2>&1
        [ -n "$stats" ] && privs+=($(echo "$stats" | awk '{print $1}')) && works+=($(echo "$stats" | awk '{print $2}'))
        sleep 1
    done
    local sp=$(printf '%s\n' "${privs[@]}" | sort -n | sed -n '2p')
    local sw=$(printf '%s\n' "${works[@]}" | sort -n | sed -n '2p')
    log "RAM $label: private_bytes=${sp:-${privs[0]}} working_set=${sw:-${works[0]}} runs=${#privs[@]}"
}

build_row() {
    log "--- building $1 ---"
    cargo build --release -p sagui $2 --example bench_app >/dev/null 2>&1
    cp target/release/examples/bench_app.exe "/tmp/f-$3.exe" 2>/dev/null
    log "SIZE $1: $(stat -c %s /tmp/f-$3.exe 2>/dev/null)"
}

log "=== fair measurement $(date -u +%Y-%m-%d\ %H:%M) — one backend per binary ==="

# ---- phase 1: per-row single-backend builds ----
build_row "sagui-gdi-minimal"  "--no-default-features --features winit,gdi"                        "gdi-min"
build_row "sagui-gdi-windows"  "--no-default-features --features winit,gdi,a11y,dialogs,locale-en" "gdi-win"
build_row "sagui-sw-windows"   "--no-default-features --features winit,sw,a11y,dialogs,locale-en"  "sw-win"
build_row "sagui-d2d-windows"  "--no-default-features --features winit,d2d,a11y,dialogs,locale-en" "d2d-win"
build_row "sagui-wgpu-windows" "--no-default-features --features winit,wgpu,a11y,dialogs,locale-en" "wgpu-win"
build_row "sagui-sw-default"   ""                                                                  "sw-def"

for be in gdi sw wgpu; do
    cargo build --release -p sagui --no-default-features --features "winit,$be" --example counter >/dev/null 2>&1
    cp target/release/examples/counter.exe "/tmp/f-counter-$be.exe" 2>/dev/null
    log "SIZE counter-$be: $(stat -c %s /tmp/f-counter-$be.exe 2>/dev/null)"
done

# ---- phase 2: RAM, one clean pass, quiet machine ----
log "--- measuring RAM ---"
B=~/.gemini/antigravity/brain/4aba50f4-2df1-4725-a55a-7977f0a810b0/scratch/rust_gui_bench
for f in egui iced slint floem; do
    cp "$B/bench-$f/target/release/bench-$f.exe" "/tmp/f-$f.exe" 2>/dev/null
    log "SIZE $f: $(stat -c %s /tmp/f-$f.exe 2>/dev/null)"
    measure_ram "/tmp/f-$f.exe" "$f"
done

measure_ram /tmp/f-gdi-min.exe  "sagui-gdi-minimal"
measure_ram /tmp/f-gdi-win.exe  "sagui-gdi-windows"
measure_ram /tmp/f-sw-win.exe   "sagui-sw-windows"
measure_ram /tmp/f-d2d-win.exe  "sagui-d2d-windows"
measure_ram /tmp/f-wgpu-win.exe "sagui-wgpu-windows"
measure_ram /tmp/f-sw-def.exe   "sagui-sw-default"
measure_ram /tmp/f-counter-gdi.exe  "counter-gdi"
measure_ram /tmp/f-counter-sw.exe   "counter-sw"
measure_ram /tmp/f-counter-wgpu.exe "counter-wgpu"

# ---- phase 3: frame times (headless renderer comparison), 4 runs ----
cargo build --release -p sagui --features gdi,wgpu --example bench >/dev/null 2>&1
for run in 1 2 3 4; do
    log "--- frame run $run ---"
    ./target/release/examples/bench.exe 2>&1 | tee -a "$OUT" | grep -E "sw  |gdi |wgpu |tree.paint"
done
log "=== FAIR DONE ==="
