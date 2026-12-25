// The public enums of sagui-core are #[non_exhaustive], so outside it a `match`
// needs a `_` arm and the compiler no longer notices a variant that was
// forgotten. Where every variant must be handled, the match is tagged with
// `// handles every <Enum>`, and this checks that it names each of them.
//   node scripts/check-tagged-matches.mjs
import {readFileSync, readdirSync} from 'node:fs';
import {join, relative} from 'node:path';
import {fileURLToPath} from 'node:url';

// Every tagged match: taking a tag away fails as much as forgetting a variant.
const EXPECTED = {
    'crates/sagui-android/src/bridge.rs': ['FontWeight'],
    'crates/sagui-android/src/codes.rs': ['Permission'],
    'crates/sagui-android/src/encode.rs': ['Brush', 'PathOp', 'RenderCommand'],
    'crates/sagui-canvas/src/css.rs': ['FontWeight', 'PathOp', 'RenderCommand'],
    'crates/sagui-canvas/src/renderer.rs': ['Brush', 'PathOp', 'RenderCommand'],
    'crates/sagui-d2d/src/lib.rs': ['Brush', 'Brush', 'FontWeight', 'PathOp', 'RenderCommand'],
    'crates/sagui-gdi/src/lib.rs': ['Brush', 'FontWeight', 'PathOp', 'RenderCommand'],
    'crates/sagui-sw/src/lib.rs': ['Brush', 'PathOp', 'RenderCommand'],
    'crates/sagui-wgpu/src/lib.rs': ['RenderCommand'],
    'crates/sagui-widgets/src/shapes.rs': ['PathOp'],
    'crates/sagui-webview/src/linux_view.rs': ['NativeFocus'],
    'crates/sagui-webview/src/mac_view.rs': ['NativeFocus'],
    'crates/sagui-webview/src/windows_view.rs': ['NativeFocus'],
    'crates/sagui-widgets/src/text_edit.rs': ['ImeEvent'],
    'crates/sagui-winit/src/lib.rs': ['CursorType', 'ExternalPopupRequest', 'TrayMenuItem', 'WindowCommand'],
    'crates/sagui-winit/src/tray.rs': ['TrayMenuItem', 'TrayMenuItem'],
    'crates/sagui-winit/src/win32.rs': ['WindowBackdrop'],
    'crates/sagui/tests/theme_tokens.rs': ['Brush'],
};

const root = fileURLToPath(new URL('..', import.meta.url));

function files(directory) {
    return readdirSync(directory, {withFileTypes: true}).flatMap(entry => {
        const path = join(directory, entry.name);
        if (entry.isDirectory()) return entry.name === 'target' ? [] : files(path);
        return entry.name.endsWith('.rs') ? [path] : [];
    });
}

// The code alone: comments, strings and characters become spaces, so that
// neither a name nor a brace in them counts. Lines stay where they were.
function code(source) {
    const hidden = /\/\/[^\n]*|\/\*[\s\S]*?\*\/|b?r(#*)"[\s\S]*?"\1|b?"(?:\\[\s\S]|[^"\\])*"|b?'(?:\\[^\n']+|[^\\\n'])'/g;
    return source.replace(hidden, text => text.replace(/[^\n]/g, ' '));
}

// From the first brace at or after `from` to the one that closes it.
function block(text, from) {
    const open = text.indexOf('{', from);
    for (let at = open, depth = 0; at >= 0 && at < text.length; at++) {
        if (text[at] === '{') depth++;
        else if (text[at] === '}' && --depth === 0) return text.slice(open + 1, at);
    }
    return null;
}

const core = files(join(root, 'crates/sagui-core/src')).map(f => code(readFileSync(f, 'utf8'))).join('\n');

function variants(name) {
    const at = core.search(new RegExp(`^pub enum ${name}\\b`, 'm'));
    if (at < 0) return null;
    // What a variant holds is in brackets of some kind: take those out.
    let body = block(core, at).replace(/#\[[^\]]*\]/g, ''), before;
    do {
        before = body;
        body = body.replace(/\{[^{}]*\}|\([^()]*\)|<[^<>]*>/g, '');
    } while (body !== before);
    return body.split(',').map(v => v.trim().split(/\W/)[0]).filter(Boolean);
}

const failures = [];
const found = {};
for (const path of files(join(root, 'crates'))) {
    const source = readFileSync(path, 'utf8').replace(/\r\n/g, '\n');
    const name = relative(root, path).replaceAll('\\', '/');
    const text = code(source);
    for (const tag of source.matchAll(/^[ \t]*\/\/ handles every (\w+)[ \t]*$/gm)) {
        const [line, enumeration] = [source.slice(0, tag.index).split('\n').length, tag[1]];
        (found[name] ??= []).push(enumeration);
        const all = variants(enumeration);
        const match = /\bmatch\b/.exec(text.slice(tag.index + tag[0].length));
        const arms = match && block(text, tag.index + tag[0].length + match.index);
        if (!all?.length) failures.push(`${name}:${line}: sagui-core has no enum ${enumeration}`);
        else if (!arms) failures.push(`${name}:${line}: no match follows the tag`);
        else for (const variant of all) {
            if (!new RegExp(`\\b${enumeration}::${variant}\\b`).test(arms)) {
                failures.push(`${name}:${line}: ${enumeration}::${variant} is not named`);
            }
        }
    }
}
for (const name of new Set([...Object.keys(EXPECTED), ...Object.keys(found)])) {
    const [expected, actual] = [EXPECTED, found].map(list => [...list[name] ?? []].sort().join(', ') || 'none');
    if (expected !== actual) failures.push(`${name}: expected tags for ${expected}, found ${actual}`);
}

if (failures.length) {
    console.error(failures.join('\n'));
    process.exitCode = 1;
} else console.log(`${Object.values(found).flat().length} tagged matches name every variant`);
