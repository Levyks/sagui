package dev.sagui.android;

import android.app.Activity;
import android.content.ComponentName;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.graphics.Insets;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.widget.FrameLayout;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

/**
 * An activity that is one sagui application. The manifest names its Rust library in a
 * {@code meta-data} element called {@code dev.sagui.library}.
 */
public class SaguiActivity extends Activity implements SaguiView.Listener {
    private SaguiView view;
    private FrameLayout frame;
    private OnBackInvokedCallback back;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        System.loadLibrary(library());
        Window window = getWindow();
        if (Build.VERSION.SDK_INT >= 30) {
            window.setDecorFitsSystemWindows(false);
        } else {
            window.getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                    | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        }
        window.setStatusBarColor(0);
        window.setNavigationBarColor(0);
        if (Build.VERSION.SDK_INT >= 29) window.setNavigationBarContrastEnforced(false);
        view = new SaguiView(this);
        // The application gets what no bar, notch or keyboard covers. Its colour
        // continues behind them.
        frame = new FrameLayout(this);
        frame.addView(view);
        frame.setOnApplyWindowInsetsListener((v, insets) -> {
            if (Build.VERSION.SDK_INT >= 30) {
                Insets covered = insets.getInsets(WindowInsets.Type.systemBars()
                        | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
                v.setPadding(covered.left, covered.top, covered.right, covered.bottom);
                return WindowInsets.CONSUMED;
            }
            v.setPadding(insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(),
                    insets.getSystemWindowInsetRight(), insets.getSystemWindowInsetBottom());
            return insets.consumeSystemWindowInsets();
        });
        setContentView(frame);
        view.setListener(this);
        view.requestFocus();
        // After the view, which starts the application that is to hear of the tap.
        if (saved == null) Services.onIntent(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        // The activity is singleTask, or the intent clears what is over it.
        Services.closedPickers();
        Services.onIntent(intent);
    }

    @Override
    protected void onActivityResult(int code, int result, Intent data) {
        if (!Services.onActivityResult(code, result, data)) super.onActivityResult(code, result, data);
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        if (!Services.onRequestPermissionsResult(code, permissions, results)) {
            super.onRequestPermissionsResult(code, permissions, results);
        }
    }

    private String library() {
        try {
            ActivityInfo info = getPackageManager().getActivityInfo(
                    new ComponentName(this, getClass()), PackageManager.GET_META_DATA);
            String name = info.metaData == null ? null : info.metaData.getString("dev.sagui.library");
            if (name != null) return name;
        } catch (PackageManager.NameNotFoundException ignored) {
            // Said below.
        }
        throw new IllegalStateException("The manifest has no dev.sagui.library for " + getClass().getName());
    }

    @Override
    public void onLook(boolean dark, int color) {
        frame.setBackgroundColor(color);
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController bars = getWindow().getInsetsController();
            if (bars == null) return;
            int light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                    | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            bars.setSystemBarsAppearance(dark ? 0 : light, light);
            return;
        }
        int light = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
                | (Build.VERSION.SDK_INT >= 26 ? View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR : 0);
        View decor = getWindow().getDecorView();
        int flags = decor.getSystemUiVisibility();
        decor.setSystemUiVisibility(dark ? flags & ~light : flags | light);
    }

    @Override
    public void onTakesBack(boolean takes) {
        // Before Android 13 every Back gesture comes to onBackPressed.
        if (Build.VERSION.SDK_INT < 33) return;
        OnBackInvokedDispatcher dispatcher = getOnBackInvokedDispatcher();
        if (takes && back == null) {
            back = this::onBackPressed;
            dispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, back);
        } else if (!takes && back != null) {
            dispatcher.unregisterOnBackInvokedCallback(back);
            back = null;
        }
    }

    @Override
    public void onClose() {
        finish();
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        if (!view.back()) return;
        // As the system does by itself: the application stays ready to come back.
        if (isTaskRoot()) moveTaskToBack(true);
        else finish();
    }
}
