<#
.SYNOPSIS
Fails when an app links what only an optional feature needs.
.DESCRIPTION
Builds two apps and reads their linker maps. `minimal` has every basic control and
no optional feature: none of the symbols below may be in it. `full` uses the
features: every symbol must be in it, so that a renamed type cannot make the check
pass by matching nothing. Windows only (MSVC link maps).

A new optional feature that brings its own type gets a line in the table and a use
in src/bin/full.rs.

Why it is needed: a trait object with one implementor, passed as
`Option<Box<dyn Trait>>`, can be linked into every app. The vtable half of its `None`
is undefined, so the compiler may write the only vtable in as a constant. Tests do
not see it; the binary does.
#>
$ErrorActionPreference = 'Stop'

# Feature = module and type, and the method where the type is in every app, as their
# names appear in symbols.
$symbols = [ordered]@{
    'code box'            = 'code_box', 'Code'
    'markup links'        = 'markup_link', 'LinkWidget'
    'copyable text'       = 'rich_text', 'Selectable'
    'Rust highlighting'   = 'syntax', 'rust'
    'XML highlighting'    = 'syntax', 'xml'
    'keyword highlighting' = 'syntax', 'c_like'
    'text handle'         = 'text_handle', 'Link'
    'text suggestions'    = 'suggest', 'Suggestions'
    'select search'       = 'search', 'Line'
    'select chips'        = 'chips', 'Chips'
    'list reorder'        = 'list_reorder', 'ListReorder'
    'list group folding'  = 'list_fold', 'Folding'
    'table columns menu'  = 'configure', 'Configure'
    'table copy'          = 'copy', 'Copy'
    'table editing'       = 'edit', 'Editing'
    'table row menu'      = 'menu', 'RowMenu'
    'table reorder'       = 'reorder', 'TableReorder'
    'table search'        = 'search', 'Search'
    'tree reorder'        = 'reorder', 'Plugin'
    'tab reorder'         = 'tabs', 'TabReorder'
    'linked tabs'         = 'link', 'Linked'
    'remote source'       = 'remote', 'RemoteSource'
    'drag and drop'       = 'drag', 'Session'
    'native views'        = 'native', 'NativeState'
    'async validation'    = 'form', 'start_check'
    'clipboard files'     = 'input', 'set_files_on'
    'closing from the tab menu' = 'menu', 'PopupMenuWidget', 'closing_event'
    'row alignment by controls' = 'stack', 'StackPanelWidget', 'measure_controls'
    'wrap alignment by controls' = 'wrap', 'WrapPanelWidget', 'measure_controls'
    'button name cutting' = 'button', 'ButtonWidget', 'shorten'
    'handles on text'     = 'finger', 'UiTree', 'paint_text_handles'
    'fingers in a line'   = 'text_edit', 'SingleLineEditor', 'finger_event'
    'fingers in a text area' = 'text_area', 'TextAreaWidget', 'finger_event'
    'bar of selected text' = 'text_tools', 'BarWidget'
    'two fingers'         = 'touch', 'TouchGesture', 'pinch_touch'
    'system services'     = 'system', 'Desktop'
    'opening a file'      = 'open', 'open'
    'showing in the file manager' = 'open', 'reveal'
    'notifications'       = 'windows', 'notify'
    'share window'        = 'windows', 'share'
    'theme scopes'        = 'tree', 'UiTree', 'sync_scopes'
    'window memory'       = 'memory', 'Memory'
    'single instance'     = 'instance', 'windows'
    'opening a table row with one click' = 'click_open', 'ClickOpen'
    'table height by rows' = 'rows_height', 'RowsHeight'
    'table row tones'     = 'tone', 'paint'
    'counting new rows'   = 'scroll', 'count'
    'counting new rows of a table' = 'arrivals', 'Newest'
    'cutting in the middle' = 'rich_text', 'trim_middle'
    'tooltip when cut'    = 'cut_tip', 'cut_tip'
    'code box marks'      = 'code_marks', 'Marks'
    'quiet code box'      = 'code_box', 'quiet_frame'
    'uneven borders'      = 'border', 'paint_uneven'
    'palette results'     = 'palette', 'Found'
    'palette remote results' = 'palette', 'Loaded'
    'palette group limit' = 'palette', 'limit'
    'sidebar header and footer' = 'parts', 'backdrop'
    'sidebar section titles' = 'parts', 'paint_title'
    'load'                = 'load', 'Loaded'
    'actions'             = 'load', 'task'
    'spawner'             = 'task', 'start_away'
    'batches'             = 'channel', 'DROPPED'
    'router'              = 'view', 'Pages'
    'links to routes'     = 'link', 'LinkWidget'
    'routes of the host'  = 'routes', 'Service'
    'autoscroll while held' = 'autoscroll', 'run'
    'info bar'            = 'info_bar', 'Bar'
    'details'             = 'details', 'Table'
    'status dot'          = 'status_dot', 'Dot'
    'metric card'         = 'metric_card', 'Card'
    'master and detail'   = 'master_detail', 'Both'
    'sidebar over routes' = 'routes', 'nav_routes'
    'bundled fonts'       = 'fonts', 'renamed'
    'the user''s languages' = 'languages', 'languages'
}

$flags = $env:RUSTFLAGS
Push-Location $PSScriptRoot
try {
    $env:RUSTFLAGS = '-C link-arg=/MAP -C symbol-mangling-version=v0'
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    $target = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).target_directory
}
finally {
    $env:RUSTFLAGS = $flags
    Pop-Location
}

$maps = @{}
foreach ($app in 'minimal', 'full') {
    # Its folder below `release` depends on the version of Cargo.
    $map = Get-ChildItem (Join-Path $target 'release') -Recurse -File -Filter "$app.map" |
        Sort-Object LastWriteTime | Select-Object -Last 1
    if (-not $map) { throw "The linker wrote no $app.map" }
    $maps[$app] = Get-Content -Raw $map.FullName
}

$leaked = @()
$stale = @()
foreach ($feature in $symbols.Keys) {
    $module, $type, $method = $symbols[$feature]
    # `<length><name>`, maybe with a back reference to the module between the two.
    $pattern = "$($module.Length)$module(I?NtB[0-9A-Za-z]*_)?$($type.Length)$type"
    if ($method) { $pattern += "$($method.Length)$method" }
    if ($maps.minimal -cmatch $pattern) { $leaked += $feature }
    if ($maps.full -cnotmatch $pattern) { $stale += $feature }
}

if ($stale) { Write-Host "Not found in the app that uses them, fix the table: $($stale -join ', ')" }
if ($leaked) { Write-Host "Linked into an app that does not use them: $($leaked -join ', ')" }
if ($stale -or $leaked) { exit 1 }
Write-Host "None of $($symbols.Count) optional features is linked into the minimal app."
