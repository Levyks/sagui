package dev.sagui.android;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.Paint;
import android.graphics.Typeface;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;

import java.lang.ref.WeakReference;
import java.nio.ByteBuffer;
import java.util.ArrayList;

/** The calls between the views of this package and the application's Rust library. */
final class Sagui {
    /** What the bits of {@link #state} mean; the same as in host.rs. */
    static final int REDRAW = 1, TAKES_BACK = 1 << 1, DARK = 1 << 2, TYPING = 1 << 3,
            MIRRORED = 1 << 4, SHOW_KEYBOARD = 1 << 5, CLOSE = 1 << 6, MAGNIFY = 1 << 7;

    /** The numbers that Painter reads; the same as in encode.rs. */
    static final int FORMAT = 2;

    static final class Font {
        final Typeface face;
        /** The system has no face as heavy or as slanted, so the glyphs are changed. */
        final boolean bolder, slanted;

        Font(Typeface face, boolean bolder, boolean slanted) {
            this.face = face;
            this.bolder = bolder;
            this.slanted = slanted;
        }

        void apply(Paint paint, float size) {
            paint.setTypeface(face);
            paint.setTextSize(size);
            paint.setFakeBoldText(bolder);
            paint.setTextSkewX(slanted ? -0.25f : 0f);
        }
    }

    static final ArrayList<Font> fonts = new ArrayList<>();
    private static final Paint measuring = textPaint();
    private static final Handler main = new Handler(Looper.getMainLooper());
    private static WeakReference<SaguiView> view = new WeakReference<>(null);

    private Sagui() {}

    static Paint textPaint() {
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG);
        paint.setHinting(Paint.HINTING_OFF);
        return paint;
    }

    static void attach(SaguiView shown, boolean dark, boolean reducedMotion, float textScale, int hold) {
        view = new WeakReference<>(shown);
        Services.attach(shown.getContext());
        int format = start(shown, dark, reducedMotion, textScale, hold);
        if (format != FORMAT) {
            throw new IllegalStateException("The Rust and Java halves of sagui-android are of "
                    + "different versions (" + format + " and " + FORMAT + "). Rebuild both.");
        }
    }

    /** Whether this is the view that shows the application now. */
    static boolean shows(SaguiView shown) {
        return view.get() == shown;
    }

    /** {@code hold} is how long a long press takes, in milliseconds. */
    static native int start(
            SaguiView view, boolean dark, boolean reducedMotion, float textScale, int hold);

    /** The commands of a frame, to be read before the next native call. */
    static native ByteBuffer frame(long nanos, int width, int height, float scale);

    static native long state(long nanos);

    static native int clearColor();

    /** What continues behind the bars. */
    static native int edgeColor();

    static native void setLook(boolean dark, float textScale, int hold);

    /** Whether the window cannot be seen. */
    static native void hidden(boolean hidden);

    /** Where to show the magnifier, x and y as floats in the upper and lower half. */
    static native long magnified();

    /** Returns whether the application may be left. */
    static native boolean back();

    static native void touch(int phase, int finger, float x, float y, long nanos);

    static native void pointer(int what, float x, float y, float dx, float dy, int modifiers, long nanos);

    static native void key(int code, int modifiers, boolean down);

    static native void type(String text);

    /** The focused field's text, or null if it is the one last given or replaced. */
    static native String changedText();

    /** Anchor and caret, in the upper and lower half. */
    static native long selection();

    static native void replace(int start, int end, String text, int anchor, int caret,
            int composingStart, int composingEnd);

    /**
     * {@code text} with every half of a character replaced. A keyboard or another
     * application may send one, and Rust has no such text: the places of what follows
     * would shift.
     */
    static String whole(String text) {
        StringBuilder fixed = null;
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            if (!Character.isSurrogate(c)) continue;
            if (Character.isHighSurrogate(c) && i + 1 < text.length()
                    && Character.isLowSurrogate(text.charAt(i + 1))) {
                i++;
                continue;
            }
            if (fixed == null) fixed = new StringBuilder(text);
            fixed.setCharAt(i, '\uFFFD');
        }
        return fixed == null ? text : fixed.toString();
    }

    // Called from Rust. All but `wake` on the UI thread.

    private static void wake() {
        main.post(() -> {
            SaguiView shown = view.get();
            if (shown != null) shown.sync();
        });
    }

    private static void defineFont(int id, String family, int weight, boolean italic) {
        Typeface regular = Typeface.create(family, Typeface.NORMAL);
        Typeface face;
        boolean bolder = false;
        if (Build.VERSION.SDK_INT >= 28) {
            face = Typeface.create(regular, weight, italic);
            bolder = weight >= 600 && face.getWeight() < 600;
        } else {
            int style = (weight >= 600 ? Typeface.BOLD : 0) | (italic ? Typeface.ITALIC : 0);
            face = Typeface.create(regular, style);
            bolder = weight >= 600 && !face.isBold();
        }
        while (fonts.size() <= id) fonts.add(null);
        fonts.set(id, new Font(face, bolder, italic && !face.isItalic()));
    }

    private static long fontMetrics(int id, float size) {
        fonts.get(id).apply(measuring, size);
        Paint.FontMetrics metrics = measuring.getFontMetrics();
        long ascent = Float.floatToRawIntBits(-metrics.ascent);
        long height = Float.floatToRawIntBits(metrics.descent - metrics.ascent);
        return ascent << 32 | height & 0xffffffffL;
    }

    private static float textWidth(int id, float size, String text) {
        fonts.get(id).apply(measuring, size);
        return measuring.measureText(text);
    }

    private static ClipboardManager clipboardManager() {
        SaguiView shown = view.get();
        if (shown == null) return null;
        return (ClipboardManager) shown.getContext().getSystemService(Context.CLIPBOARD_SERVICE);
    }

    private static String clipboard() {
        ClipboardManager manager = clipboardManager();
        ClipData clip = manager == null ? null : manager.getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) return null;
        // Not coerceToText: that opens an address another application put there, and
        // waits for that application here on the UI thread.
        ClipData.Item item = clip.getItemAt(0);
        CharSequence text = item.getText();
        if (text == null && item.getHtmlText() != null) {
            text = android.text.Html.fromHtml(item.getHtmlText(), android.text.Html.FROM_HTML_MODE_LEGACY);
        }
        return text == null ? null : whole(text.toString());
    }

    private static void setClipboard(String text) {
        ClipboardManager manager = clipboardManager();
        if (manager != null) manager.setPrimaryClip(ClipData.newPlainText(null, text));
    }
}
