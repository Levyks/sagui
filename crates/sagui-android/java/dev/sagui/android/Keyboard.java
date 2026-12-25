package dev.sagui.android;

import android.os.Build;
import android.text.Editable;
import android.text.InputType;
import android.text.Selection;
import android.text.SpannableStringBuilder;
import android.view.KeyEvent;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.CompletionInfo;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;
import android.view.inputmethod.InputMethodManager;

/**
 * What the on-screen keyboard edits: a copy of the focused field's text. Android's own
 * {@link BaseInputConnection} works on the copy; whatever it changed goes to Rust after
 * each batch, and changes made by the application come back with {@link #refresh}.
 */
final class Keyboard extends BaseInputConnection {
    /** Stands in for a text the keyboard may not see: something to delete. */
    private static final String FILLER = "  ";

    private final SaguiView view;
    private final InputMethodManager manager;
    private final boolean mirrored;
    private final SpannableStringBuilder copy = new SpannableStringBuilder();
    /** What the field holds as far as both sides know. */
    private String known = "";
    private int knownAnchor, knownCaret, knownFrom = -1, knownTo = -1;
    private int batches;
    private int extractToken = -1;
    /** Another connection, or none, is the view's: nothing here may reach the field now. */
    boolean dead;

    Keyboard(SaguiView view, InputMethodManager manager, boolean mirrored, Keyboard before) {
        super(view, true);
        this.view = view;
        this.manager = manager;
        this.mirrored = mirrored;
        if (mirrored) {
            // The field gives its text once; the keyboard before this one has it.
            String text = Sagui.changedText();
            take(text != null ? text : before != null && before.mirrored ? before.known : "");
        } else {
            fill();
        }
    }

    static void describe(EditorInfo info, long state) {
        int kind = (int) (state >> 8) & 0xff;
        int type = InputType.TYPE_CLASS_TEXT;
        boolean lines = kind == 3 || kind == 4;
        switch (kind) {
            case 1:
                type |= InputType.TYPE_TEXT_VARIATION_PASSWORD;
                break;
            case 2:
                type = InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL;
                break;
            case 3:
                type |= InputType.TYPE_TEXT_FLAG_MULTI_LINE | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
                        | InputType.TYPE_TEXT_FLAG_AUTO_CORRECT;
                break;
            case 4:
                type |= InputType.TYPE_TEXT_FLAG_MULTI_LINE | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
                break;
            default:
                type |= InputType.TYPE_TEXT_FLAG_AUTO_CORRECT;
        }
        // A field that keeps its text to itself gives nothing to suggest from.
        if ((state & Sagui.MIRRORED) == 0 && kind == 0) type |= InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
        info.inputType = type;
        info.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI
                | (lines ? EditorInfo.IME_FLAG_NO_ENTER_ACTION : EditorInfo.IME_ACTION_DONE);
        // Nothing of a password is to be learned.
        if (kind == 1 && Build.VERSION.SDK_INT >= 26) {
            info.imeOptions |= EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING;
        }
        info.initialSelStart = info.initialSelEnd = 0;
    }

    void begin(EditorInfo info) {
        info.initialSelStart = Selection.getSelectionStart(copy);
        info.initialSelEnd = Selection.getSelectionEnd(copy);
        info.initialCapsMode = getCursorCapsMode(info.inputType);
        if (Build.VERSION.SDK_INT >= 30) info.setInitialSurroundingText(copy);
    }

    private void fill() {
        copy.clear();
        copy.append(FILLER);
        Selection.setSelection(copy, FILLER.length());
        known = FILLER;
    }

    private void take(String text) {
        if (text != null) {
            copy.replace(0, copy.length(), text);
            removeComposingSpans(copy);
            known = text;
            knownFrom = knownTo = -1;
        }
        long selection = Sagui.selection();
        knownAnchor = Math.min((int) (selection >> 32), known.length());
        knownCaret = Math.min((int) selection, known.length());
        Selection.setSelection(copy, knownAnchor, knownCaret);
    }

    /**
     * The application may have changed the text or the selection. {@code byKey} is true
     * if a key did, which the keyboard may have sent itself.
     */
    void refresh(boolean byKey) {
        if (!mirrored || batches > 0) return;
        int anchor = knownAnchor, caret = knownCaret;
        boolean composing = getComposingSpanStart(copy) >= 0;
        String text = Sagui.changedText();
        take(text);
        if (text != null && (composing || !byKey)) {
            // The word being composed is gone, so the keyboard has to start over.
            view.restartKeyboard();
        } else if (text != null) {
            // Starting over would end a Backspace that is held down.
            tellSelection();
        } else if (anchor != knownAnchor || caret != knownCaret) {
            tellSelection();
        }
    }

    private void tellSelection() {
        int from = Selection.getSelectionStart(copy), to = Selection.getSelectionEnd(copy);
        manager.updateSelection(view, Math.min(from, to), Math.max(from, to),
                getComposingSpanStart(copy), getComposingSpanEnd(copy));
        if (extractToken >= 0) manager.updateExtractedText(view, extractToken, extract());
    }

    @Override
    public Editable getEditable() {
        return copy;
    }

    @Override
    public boolean beginBatchEdit() {
        batches++;
        return true;
    }

    @Override
    public boolean endBatchEdit() {
        if (batches > 0 && --batches == 0) send();
        return batches > 0;
    }

    /** A tap may have moved the caret away from a word composed in a hidden text. */
    void settle() {
        if (!mirrored && getComposingSpanStart(copy) >= 0) view.restartKeyboard();
    }

    /** Tells the field what became of the copy. */
    private void send() {
        // The keyboard finishes an old connection after the focus has moved on.
        if (dead) return;
        String now = copy.toString();
        if (!mirrored) {
            // A word being composed is given whole each time, so the copy is kept
            // until it is done and only the difference is typed.
            boolean composing = getComposingSpanStart(copy) >= 0;
            if (now.equals(known) && (composing || now.equals(FILLER))) return;
            int same = common(known, now, Math.min(known.length(), now.length()));
            for (int i = known.codePointCount(same, known.length()); i > 0; i--) press(4);
            if (now.length() > same) typed(now.substring(same));
            known = now;
            if (!composing) fill();
            tellSelection();
            view.sync();
            return;
        }
        int anchor = Math.max(0, Selection.getSelectionStart(copy));
        int caret = Math.max(0, Selection.getSelectionEnd(copy));
        int from = getComposingSpanStart(copy), to = getComposingSpanEnd(copy);
        boolean edited = !now.equals(known);
        if (!edited && anchor == knownAnchor && caret == knownCaret && from == knownFrom && to == knownTo) return;
        // Repeated letters leave the place of an edit open: it is at the caret.
        int limit = Math.min(Math.min(known.length(), now.length()),
                Math.min(Math.min(knownAnchor, knownCaret), Math.min(anchor, caret)));
        int before = common(known, now, limit);
        int after = 0, rest = Math.min(known.length(), now.length()) - before;
        while (after < rest && known.charAt(known.length() - 1 - after) == now.charAt(now.length() - 1 - after)) after++;
        if (after > 0 && Character.isLowSurrogate(now.charAt(now.length() - after))) after--;
        int start = before, end = known.length() - after;
        String text = now.substring(before, now.length() - after);
        known = now;
        knownAnchor = anchor;
        knownCaret = caret;
        knownFrom = from;
        knownTo = to;
        if (!edited) {
            start = end = 0;
            text = "";
        }
        Sagui.replace(start, end, Sagui.whole(text), anchor, caret, from, to);
        view.sync();
        tellSelection();
    }

    private static int common(String a, String b, int limit) {
        int same = 0;
        while (same < limit && a.charAt(same) == b.charAt(same)) same++;
        // Never between the halves of a character.
        if (same > 0 && Character.isHighSurrogate(a.charAt(same - 1))) same--;
        return same;
    }

    private void press(int key) {
        Sagui.key(key, 0, true);
        Sagui.key(key, 0, false);
    }

    private void typed(String text) {
        if (text.equals("\n")) press(1);
        else Sagui.type(Sagui.whole(text));
    }

    // The base class changes the copy in these outside any batch as well.

    @Override
    public boolean commitText(CharSequence text, int position) {
        beginBatchEdit();
        boolean done = super.commitText(text, position);
        endBatchEdit();
        return done;
    }

    @Override
    public boolean setComposingText(CharSequence text, int position) {
        beginBatchEdit();
        boolean done = super.setComposingText(text, position);
        endBatchEdit();
        return done;
    }

    @Override
    public boolean setComposingRegion(int start, int end) {
        beginBatchEdit();
        boolean done = super.setComposingRegion(start, end);
        endBatchEdit();
        return done;
    }

    @Override
    public boolean finishComposingText() {
        beginBatchEdit();
        boolean done = super.finishComposingText();
        endBatchEdit();
        return done;
    }

    @Override
    public boolean deleteSurroundingText(int before, int after) {
        beginBatchEdit();
        boolean done = super.deleteSurroundingText(before, after);
        endBatchEdit();
        return done;
    }

    @Override
    public boolean setSelection(int start, int end) {
        beginBatchEdit();
        boolean done = super.setSelection(start, end);
        endBatchEdit();
        return done;
    }

    @Override
    public boolean commitCompletion(CompletionInfo text) {
        return commitText(text.getText(), 1);
    }

    @Override
    public boolean performEditorAction(int action) {
        press(1);
        manager.hideSoftInputFromWindow(view.getWindowToken(), 0);
        view.sync();
        return true;
    }

    @Override
    public boolean performContextMenuAction(int id) {
        int letter = id == android.R.id.selectAll ? 'a' : id == android.R.id.copy ? 'c'
                : id == android.R.id.cut ? 'x' : id == android.R.id.paste ? 'v' : 0;
        if (letter == 0) return false;
        Sagui.key(1000 + letter, 2, true);
        Sagui.key(1000 + letter, 2, false);
        view.sync();
        return true;
    }

    @Override
    public ExtractedText getExtractedText(ExtractedTextRequest request, int flags) {
        if (!mirrored) return null;
        if ((flags & GET_EXTRACTED_TEXT_MONITOR) != 0) extractToken = request.token;
        return extract();
    }

    private ExtractedText extract() {
        ExtractedText text = new ExtractedText();
        text.text = copy.toString();
        text.partialStartOffset = text.partialEndOffset = -1;
        text.selectionStart = Selection.getSelectionStart(copy);
        text.selectionEnd = Selection.getSelectionEnd(copy);
        return text;
    }

    /** The number bridge.rs knows a key by, or -1. */
    static int code(KeyEvent event) {
        int key = event.getKeyCode();
        if (key >= KeyEvent.KEYCODE_F1 && key <= KeyEvent.KEYCODE_F12) return 101 + key - KeyEvent.KEYCODE_F1;
        switch (key) {
            case KeyEvent.KEYCODE_TAB: return 0;
            case KeyEvent.KEYCODE_ENTER:
            case KeyEvent.KEYCODE_NUMPAD_ENTER:
            case KeyEvent.KEYCODE_DPAD_CENTER: return 1;
            case KeyEvent.KEYCODE_SPACE: return 2;
            case KeyEvent.KEYCODE_ESCAPE: return 3;
            case KeyEvent.KEYCODE_DEL: return 4;
            case KeyEvent.KEYCODE_FORWARD_DEL: return 5;
            case KeyEvent.KEYCODE_DPAD_LEFT: return 6;
            case KeyEvent.KEYCODE_DPAD_RIGHT: return 7;
            case KeyEvent.KEYCODE_DPAD_UP: return 8;
            case KeyEvent.KEYCODE_DPAD_DOWN: return 9;
            case KeyEvent.KEYCODE_MOVE_HOME: return 10;
            case KeyEvent.KEYCODE_MOVE_END: return 11;
            case KeyEvent.KEYCODE_PAGE_UP: return 12;
            case KeyEvent.KEYCODE_PAGE_DOWN: return 13;
            case KeyEvent.KEYCODE_INSERT: return 14;
            case KeyEvent.KEYCODE_MENU: return 15;
        }
        int plain = event.getUnicodeChar(0);
        // The number pad has its characters only with Num Lock.
        if (plain == 0) plain = event.getUnicodeChar();
        return plain > 0 && (plain & 0x80000000) == 0 ? 1000 + Character.toLowerCase(plain) : -1;
    }

    static int modifiers(int meta) {
        return ((meta & KeyEvent.META_SHIFT_ON) != 0 ? 1 : 0) | ((meta & KeyEvent.META_CTRL_ON) != 0 ? 2 : 0)
                | ((meta & KeyEvent.META_ALT_ON) != 0 ? 4 : 0) | ((meta & KeyEvent.META_META_ON) != 0 ? 8 : 0);
    }
}
