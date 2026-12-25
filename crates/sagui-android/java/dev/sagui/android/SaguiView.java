package dev.sagui.android;

import android.animation.ValueAnimator;
import android.annotation.TargetApi;
import android.content.Context;
import android.content.res.Configuration;
import android.graphics.Canvas;
import android.os.Build;
import android.text.TextUtils;
import android.view.HapticFeedbackConstants;
import android.view.InputDevice;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.accessibility.AccessibilityManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.widget.Magnifier;

import java.nio.ByteBuffer;

/**
 * Shows the sagui application of this process. The library with the Rust code must be
 * loaded before a view is made. There is one application, shown by the newest view.
 */
public final class SaguiView extends View {
    /** What the view asks of whoever shows it. */
    public interface Listener {
        /** The bars are now over a light or dark window of this colour. */
        void onLook(boolean dark, int color);

        /** Whether the application wants the next Back gesture for itself. */
        void onTakesBack(boolean takes);

        void onClose();
    }

    private final Painter painter = new Painter();
    private final InputMethodManager keyboards;
    private final DeadKeys accents = new DeadKeys(KeyCharacterMap::getDeadChar);
    private float scale;
    private final Runnable timer = this::sync;
    private Listener listener;
    private Magnifier magnifier;
    /** What is told now comes from a key. */
    private boolean byKey;
    private Keyboard keyboard;
    private long state;
    private int color;
    private boolean told, syncing;

    public SaguiView(Context context) {
        super(context);
        setFocusable(true);
        setFocusableInTouchMode(true);
        if (Build.VERSION.SDK_INT >= 26) setDefaultFocusHighlightEnabled(false);
        keyboards = (InputMethodManager) context.getSystemService(Context.INPUT_METHOD_SERVICE);
        scale = context.getResources().getDisplayMetrics().density;
        attach();
    }

    private void attach() {
        boolean still = Build.VERSION.SDK_INT >= 26 && !ValueAnimator.areAnimatorsEnabled();
        Configuration config = getResources().getConfiguration();
        Sagui.attach(this, isDark(config), still, config.fontScale, ViewConfiguration.getLongPressTimeout());
    }

    /** Takes the application back from a newer view, once this one is seen again. */
    private void claim() {
        if (Sagui.shows(this)) return;
        attach();
        told = false;
        sync();
        invalidate();
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        claim();
    }

    @Override
    protected void onWindowVisibilityChanged(int visibility) {
        super.onWindowVisibilityChanged(visibility);
        if (visibility == VISIBLE) claim();
        // Refreshing on a timer pauses while the activity is in the background.
        if (Sagui.shows(this)) Sagui.hidden(visibility != VISIBLE);
    }

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (!focused) return;
        claim();
        // The time for a long press can be changed without a new configuration.
        look(getResources().getConfiguration());
    }

    private void look(Configuration config) {
        Sagui.setLook(isDark(config), config.fontScale, ViewConfiguration.getLongPressTimeout());
    }

    @Override
    protected void onDetachedFromWindow() {
        removeCallbacks(timer);
        if (Build.VERSION.SDK_INT >= 28 && magnifier != null) {
            magnifier.dismiss();
            magnifier = null;
        }
        super.onDetachedFromWindow();
    }

    public void setListener(Listener listener) {
        this.listener = listener;
        told = false;
        sync();
    }

    /** The Back gesture. Returns whether the application may be left. */
    public boolean back() {
        boolean leave = Sagui.back();
        sync();
        return leave;
    }

    private static boolean isDark(Configuration config) {
        return (config.uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
    }

    @Override
    protected void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        // The display's size can be changed in the system's settings.
        scale = getResources().getDisplayMetrics().density;
        look(config);
        invalidate();
        sync();
    }

    /**
     * Always the whole window. Small views of their own for what moves made Android draw
     * 21 times fewer pixels for two spinners, and the phone it was measured on drew the
     * same current from its battery: showing a frame at all is what costs.
     */
    @Override
    protected void onDraw(Canvas canvas) {
        if (getWidth() == 0 || getHeight() == 0 || !Sagui.shows(this)) return;
        ByteBuffer commands = Sagui.frame(System.nanoTime(), getWidth(), getHeight(), scale);
        if (commands == null) return;
        canvas.drawColor(Sagui.clearColor());
        painter.draw(canvas, commands);
        sync();
    }

    private void syncKey() {
        byKey = true;
        sync();
        byKey = false;
    }

    /** Does what the application wants after an event, a frame or a timer. */
    void sync() {
        // Talking to the keyboard can bring us here again.
        if (syncing || !Sagui.shows(this)) return;
        syncing = true;
        long before = state;
        state = Sagui.state(System.nanoTime());
        long changed = before ^ state;
        if ((state & Sagui.REDRAW) != 0) invalidate();
        removeCallbacks(timer);
        long wait = state >>> 32;
        if (wait > 0) postDelayed(timer, wait);
        vibrate((int) (state >> 24) & 7);
        if (Build.VERSION.SDK_INT >= 28) magnify();
        syncing = false;

        boolean typing = (state & Sagui.TYPING) != 0;
        if ((changed >> 16 & 0xff) != 0 || (changed & (Sagui.TYPING | Sagui.MIRRORED | 0xff00)) != 0) {
            accents.forget();
            if (keyboard != null || typing) restartKeyboard();
            if (!typing) {
                keyboard = null;
                keyboards.hideSoftInputFromWindow(getWindowToken(), 0);
            }
        } else if (typing && keyboard != null) {
            keyboard.refresh(byKey);
        }
        if ((state & Sagui.SHOW_KEYBOARD) != 0) {
            requestFocus();
            keyboards.showSoftInput(this, 0);
        }
        if (listener != null) {
            int now = Sagui.edgeColor();
            if (!told || now != color || (changed & Sagui.DARK) != 0) {
                color = now;
                listener.onLook((state & Sagui.DARK) != 0, now);
            }
            if (!told || (changed & Sagui.TAKES_BACK) != 0) {
                listener.onTakesBack((state & Sagui.TAKES_BACK) != 0);
            }
            told = true;
            if ((state & Sagui.CLOSE) != 0) listener.onClose();
        }
    }

    /** Starts the keyboard over. The connection it has now is done with. */
    void restartKeyboard() {
        // Marked first: restartInput finishes it, on whatever has the focus now.
        if (keyboard != null) keyboard.dead = true;
        keyboards.restartInput(this);
    }

    private void vibrate(int kind) {
        if (kind == 0) return;
        int effect = HapticFeedbackConstants.LONG_PRESS;
        if (kind == 2) {
            effect = Build.VERSION.SDK_INT >= 27 ? HapticFeedbackConstants.TEXT_HANDLE_MOVE
                    : HapticFeedbackConstants.CLOCK_TICK;
        } else if (kind == 3) {
            effect = Build.VERSION.SDK_INT >= 30 ? HapticFeedbackConstants.CONFIRM
                    : HapticFeedbackConstants.VIRTUAL_KEY;
        } else if (kind == 4 && Build.VERSION.SDK_INT >= 30) {
            effect = HapticFeedbackConstants.REJECT;
        }
        performHapticFeedback(effect);
    }

    /** The system's magnifier, over text that a finger hides while it selects. */
    @TargetApi(28)
    private void magnify() {
        if ((state & Sagui.MAGNIFY) != 0) {
            if (magnifier == null) {
                magnifier = Build.VERSION.SDK_INT >= 29 ? new Magnifier.Builder(this).build()
                        : new Magnifier(this);
            }
            long at = Sagui.magnified();
            magnifier.show(Float.intBitsToFloat((int) (at >> 32)) * scale,
                    Float.intBitsToFloat((int) at) * scale);
        } else if (magnifier != null) {
            magnifier.dismiss();
            magnifier = null;
        }
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return (state & Sagui.TYPING) != 0;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo info) {
        if ((state & Sagui.TYPING) == 0) {
            keyboard = null;
            return null;
        }
        Keyboard.describe(info, state);
        Keyboard old = keyboard;
        if (old != null) old.dead = true;
        keyboard = new Keyboard(this, keyboards, (state & Sagui.MIRRORED) != 0, old);
        keyboard.begin(info);
        return keyboard;
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (event.getActionMasked() == MotionEvent.ACTION_DOWN) {
            accents.forget();
            if (keyboard != null) keyboard.settle();
        }
        if (event.isFromSource(InputDevice.SOURCE_MOUSE)) return mouse(event);
        int phase;
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                requestFocus();
                // fall through
            case MotionEvent.ACTION_POINTER_DOWN:
                phase = 0;
                break;
            case MotionEvent.ACTION_MOVE:
                for (int i = 0; i < event.getHistorySize(); i++) {
                    for (int p = 0; p < event.getPointerCount(); p++) {
                        Sagui.touch(1, event.getPointerId(p), event.getHistoricalX(p, i) / scale,
                                event.getHistoricalY(p, i) / scale, event.getHistoricalEventTime(i) * 1000000);
                    }
                }
                for (int p = 0; p < event.getPointerCount(); p++) touch(event, 1, p);
                sync();
                return true;
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_POINTER_UP:
                phase = 2;
                break;
            case MotionEvent.ACTION_CANCEL:
                phase = 3;
                break;
            default:
                return super.onTouchEvent(event);
        }
        touch(event, phase, event.getActionIndex());
        sync();
        return true;
    }

    private void touch(MotionEvent event, int phase, int index) {
        Sagui.touch(phase, event.getPointerId(index), event.getX(index) / scale, event.getY(index) / scale,
                event.getEventTime() * 1000000);
    }

    private boolean mouse(MotionEvent event) {
        int what;
        float dx = 0, dy = 0;
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_HOVER_ENTER:
            case MotionEvent.ACTION_HOVER_MOVE:
            case MotionEvent.ACTION_MOVE:
                what = 0;
                break;
            case MotionEvent.ACTION_HOVER_EXIT:
                // Also sent just before a press.
                if (event.getButtonState() != 0) return true;
                what = 1;
                break;
            case MotionEvent.ACTION_BUTTON_PRESS:
                requestFocus();
                what = 2 | button(event) << 8;
                break;
            case MotionEvent.ACTION_BUTTON_RELEASE:
                what = 3 | button(event) << 8;
                break;
            case MotionEvent.ACTION_SCROLL:
                what = 4;
                dx = -event.getAxisValue(MotionEvent.AXIS_HSCROLL);
                dy = event.getAxisValue(MotionEvent.AXIS_VSCROLL);
                break;
            default:
                return true;
        }
        Sagui.pointer(what, event.getX() / scale, event.getY() / scale, dx, dy,
                Keyboard.modifiers(event.getMetaState()), event.getEventTime() * 1000000);
        sync();
        return true;
    }

    private static int button(MotionEvent event) {
        switch (event.getActionButton()) {
            case MotionEvent.BUTTON_SECONDARY: return 1;
            case MotionEvent.BUTTON_TERTIARY: return 2;
            case MotionEvent.BUTTON_BACK: return 3;
            case MotionEvent.BUTTON_FORWARD: return 4;
            default: return 0;
        }
    }

    @Override
    public boolean dispatchHoverEvent(MotionEvent event) {
        if (!event.isFromSource(InputDevice.SOURCE_MOUSE)) return super.dispatchHoverEvent(event);
        // AccessKit's hover listener answers for the mouse too, so that onHoverEvent
        // never comes, and builds the accessibility tree at the first move. Only a
        // screen reader needs it to hear of the mouse.
        AccessibilityManager readers =
                (AccessibilityManager) getContext().getSystemService(Context.ACCESSIBILITY_SERVICE);
        if (readers.isTouchExplorationEnabled()) super.dispatchHoverEvent(event);
        return mouse(event);
    }

    @Override
    public boolean onGenericMotionEvent(MotionEvent event) {
        return event.isFromSource(InputDevice.SOURCE_MOUSE) ? mouse(event) : super.onGenericMotionEvent(event);
    }

    @Override
    public boolean onKeyDown(int key, KeyEvent event) {
        // Keys of their own for these, on some keyboards.
        int letter = key == KeyEvent.KEYCODE_CUT ? 'x' : key == KeyEvent.KEYCODE_COPY ? 'c'
                : key == KeyEvent.KEYCODE_PASTE ? 'v' : 0;
        if (letter != 0) {
            Sagui.key(1000 + letter, 2, true);
            Sagui.key(1000 + letter, 2, false);
            sync();
            return true;
        }
        int modifiers = Keyboard.modifiers(event.getMetaState());
        int typed = event.getUnicodeChar();
        boolean command = (modifiers & ~1) != 0 && !event.isAltPressed();
        boolean dead = (typed & KeyCharacterMap.COMBINING_ACCENT) != 0;
        if (dead && !command && (state & Sagui.TYPING) != 0) {
            type(accents.dead(typed & KeyCharacterMap.COMBINING_ACCENT_MASK));
            syncKey();
            return true;
        }
        // Takes back an accent that waits, and nothing else.
        if (accents.waiting() && key == KeyEvent.KEYCODE_DEL) {
            accents.forget();
            return true;
        }
        int code = Keyboard.code(event);
        if (code < 0 || event.isSystem() && key != KeyEvent.KEYCODE_MENU) return super.onKeyDown(key, event);
        Sagui.key(code, modifiers, true);
        if (typed >= ' ' && !dead && !command) {
            type(accents.typed(typed));
        } else if (!KeyEvent.isModifierKey(key)) {
            accents.forget();
        }
        syncKey();
        return true;
    }

    private static void type(String text) {
        if (!text.isEmpty()) Sagui.type(text);
    }

    @Override
    public boolean onKeyUp(int key, KeyEvent event) {
        int code = Keyboard.code(event);
        if (code < 0 || event.isSystem() && key != KeyEvent.KEYCODE_MENU) return super.onKeyUp(key, event);
        Sagui.key(code, Keyboard.modifiers(event.getMetaState()), false);
        syncKey();
        return true;
    }

    /** Characters with no key of their own, from older keyboards. */
    @Override
    public boolean onKeyMultiple(int key, int count, KeyEvent event) {
        String text = event.getCharacters();
        if (TextUtils.isEmpty(text)) return super.onKeyMultiple(key, count, event);
        Sagui.type(Sagui.whole(text));
        sync();
        return true;
    }
}
