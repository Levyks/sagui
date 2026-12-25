package dev.sagui.android;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.Paint;
import android.graphics.Typeface;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.lang.ref.WeakReference;
import java.nio.ByteBuffer;
import java.util.ArrayList;

/** The calls between the views of this package and the application's Rust library. */
final class Sagui {
    /** What the bits of {@link #state} mean; the same as in host.rs. */
    static final int REDRAW = 1, TAKES_BACK = 1 << 1, DARK = 1 << 2, TYPING = 1 << 3,
            MIRRORED = 1 << 4, SHOW_KEYBOARD = 1 << 5, CLOSE = 1 << 6, MAGNIFY = 1 << 7;

    /** The numbers that Painter reads; the same as in encode.rs. */
    static final int FORMAT = 3;

    static final class Font {
        final Typeface face;
        /** The system has no face as heavy or as slanted, so the glyphs are changed. */
        final boolean bolder, slanted;
        final boolean tabular;
        /** Extra space after each character, in ems. */
        final float spacing;

        Font(Typeface face, boolean bolder, boolean slanted, boolean tabular, float spacing) {
            this.face = face;
            this.bolder = bolder;
            this.slanted = slanted;
            this.tabular = tabular;
            this.spacing = spacing;
        }

        void apply(Paint paint, float size) {
            paint.setTypeface(face);
            paint.setTextSize(size);
            paint.setFakeBoldText(bolder);
            paint.setTextSkewX(slanted ? -0.25f : 0f);
            paint.setFontFeatureSettings(tabular ? "'tnum'" : null);
            paint.setLetterSpacing(spacing);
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

    /** The files of the fonts the application brought. */
    private static final ArrayList<File> files = new ArrayList<>();

    /** Keeps a font file of the application, and returns its number, or -1. */
    private static int addFont(byte[] data) {
        File file = new File(Services.context().getCacheDir(), "sagui-font-" + files.size());
        try (FileOutputStream out = new FileOutputStream(file)) {
            out.write(data);
        } catch (IOException error) {
            android.util.Log.w("sagui", "a font could not be written", error);
            return -1;
        }
        files.add(file);
        return files.size() - 1;
    }

    /** A font of the application's own: the face which Rust chose for the weight. */
    private static Typeface bundled(int file, int weight, boolean variable) {
        if (variable && Build.VERSION.SDK_INT >= 26) {
            return new Typeface.Builder(files.get(file))
                    .setFontVariationSettings("'wght' " + weight)
                    .build();
        }
        return Typeface.createFromFile(files.get(file));
    }

    private static void defineFont(int id, String family, int weight, boolean italic,
            boolean tabular, float spacing, int file, int drawn, boolean slanted,
            boolean variable) {
        Typeface regular = file >= 0 ? null : Typeface.create(family, Typeface.NORMAL);
        Typeface face;
        boolean bolder = false;
        if (file >= 0) {
            face = bundled(file, drawn, variable);
            bolder = weight >= 600 && drawn < 600;
        } else if (Build.VERSION.SDK_INT >= 28) {
            face = Typeface.create(regular, weight, italic);
            bolder = weight >= 600 && face.getWeight() < 600;
        } else {
            int style = (weight >= 600 ? Typeface.BOLD : 0) | (italic ? Typeface.ITALIC : 0);
            face = Typeface.create(regular, style);
            bolder = weight >= 600 && !face.isBold();
        }
        while (fonts.size() <= id) fonts.add(null);
        boolean lean = italic && !(file >= 0 ? slanted : face.isItalic());
        fonts.set(id, new Font(face, bolder, lean, tabular, spacing));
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
