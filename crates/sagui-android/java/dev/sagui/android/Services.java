package dev.sagui.android;

import android.Manifest;
import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ComponentName;
import android.content.ContentResolver;
import android.content.Context;
import android.content.ContextWrapper;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.ProviderInfo;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.provider.DocumentsContract;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.util.SparseArray;
import android.webkit.MimeTypeMap;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.lang.ref.WeakReference;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashSet;
import java.util.List;

/**
 * Links, sharing, files, permissions and notifications for the Rust library.
 *
 * <p>An activity other than {@link SaguiActivity} that shows a {@link SaguiView} passes
 * its {@code onActivityResult}, {@code onRequestPermissionsResult} and new intents on to
 * the methods here, or the callbacks in Rust never come.
 */
public final class Services {
    private static final int NOTIFICATIONS = 0, CAMERA = 1, MICROPHONE = 2, LOCATION = 3;
    /** How a permission stands; the same as in services.rs. */
    private static final int GRANTED = 0, DENIED = 1, PROMPT = 2, UNDECLARED = 3;

    private static final String CHANNEL = "sagui";
    private static final String TAPPED = "dev.sagui.notification", SECRET = "dev.sagui.secret";
    /** Above what an application is likely to use itself. */
    private static final int FIRST_CODE = 0x5A00;

    private static final class Pending {
        final long ticket;
        /** What to write when the user has chosen where, or null. */
        final byte[] bytes;
        /** For a permission: its number, else -1. */
        final int permission;

        Pending(long ticket, byte[] bytes, int permission) {
            this.ticket = ticket;
            this.bytes = bytes;
            this.permission = permission;
        }
    }

    // Static, so that requests outlive an activity that is made anew.
    private static final SparseArray<Pending> pending = new SparseArray<>();
    private static final Handler main = new Handler(Looper.getMainLooper());
    // What a background thread may still use after the activity is gone.
    private static volatile Context app;
    /** The activity of the newest view, its name kept for notifications. */
    private static volatile WeakReference<Activity> shownBy = new WeakReference<>(null);
    private static volatile ComponentName component;
    private static int codes;

    private Services() {}

    // Results go to Rust through `main`, never from inside a call that Rust made.

    private static native void picked(long ticket, String[] uris, String[] names, String[] mimes,
            long[] sizes);

    /** {@code error} is null when the file was written, "cancelled" or why not. */
    private static native void saved(long ticket, String error);

    private static native void permitted(long ticket, int state);

    private static native void tapped(int id);

    private static native void opened(String url);

    static void attach(Context shown) {
        boolean first = app == null;
        app = shown.getApplicationContext();
        Context at = shown;
        while (at instanceof ContextWrapper && !(at instanceof Activity)) {
            at = ((ContextWrapper) at).getBaseContext();
        }
        Activity found = at instanceof Activity ? (Activity) at : null;
        shownBy = new WeakReference<>(found);
        if (found != null) component = found.getComponentName();
        if (!first) return;
        File root = shareRoot();
        new Thread(() -> forget(root)).start();
    }

    /** Removes what was shared more than a day ago: whoever got it has read it. */
    private static void forget(File root) {
        File[] old = root.listFiles();
        if (old == null) return;
        long yesterday = System.currentTimeMillis() - 24 * 60 * 60 * 1000;
        for (File folder : old) {
            if (folder.lastModified() < yesterday) delete(folder);
        }
    }

    /**
     * Whether an address that another application answered with is a document of its
     * own. One of this application's files, by path or through its provider, would be
     * read or overwritten with this application's rights.
     */
    private static boolean foreign(Uri uri) {
        if (uri == null || !ContentResolver.SCHEME_CONTENT.equals(uri.getScheme())) return false;
        // "user@authority" names a provider of another user.
        String authority = uri.getAuthority();
        if (authority == null) return false;
        ProviderInfo provider = context().getPackageManager()
                .resolveContentProvider(authority.substring(authority.lastIndexOf('@') + 1), 0);
        return provider == null || !context().getPackageName().equals(provider.packageName);
    }

    /**
     * A file that no backup takes to another device, where the system would not know
     * what was asked here.
     */
    private static File kept(String name) {
        File folder = new File(context().getNoBackupFilesDir(), "sagui");
        folder.mkdirs();
        return new File(folder, name);
    }

    /** Known only to this application, so that no other can say a notification was tapped. */
    private static synchronized String secret() {
        File file = kept("secret");
        try {
            if (file.length() > 0) {
                return new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8);
            }
            String secret = java.util.UUID.randomUUID().toString();
            Files.write(file.toPath(), secret.getBytes(StandardCharsets.UTF_8));
            return secret;
        } catch (IOException error) {
            throw new IllegalStateException(error);
        }
    }

    private static Context context() {
        Context at = app;
        if (at == null) throw new IllegalStateException("there is no view");
        return at;
    }

    /** For what only an activity can do. */
    private static Activity activity() {
        Activity at = shownBy.get();
        if (at == null || at.isDestroyed()) throw new IllegalStateException("there is no activity");
        return at;
    }

    private static int remember(long ticket, byte[] bytes, int permission) {
        int code = FIRST_CODE + (codes++ & 0xff);
        pending.put(code, new Pending(ticket, bytes, permission));
        return code;
    }

    private static String why(Exception error) {
        return error.getMessage() == null ? error.toString() : error.getMessage();
    }

    // Called from Rust. Those that return a String answer null when all went well,
    // "denied", or why it did not work.

    static String openUrl(String url) {
        try {
            Intent view = new Intent(Intent.ACTION_VIEW, Uri.parse(url).normalizeScheme());
            view.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            context().startActivity(view);
            return null;
        } catch (ActivityNotFoundException error) {
            return "no application opens this address";
        } catch (Exception error) {
            return why(error);
        }
    }

    private static File shareRoot() {
        return new File(context().getCacheDir(), SharedFiles.DIRECTORY);
    }

    private static void delete(File file) {
        File[] inside = file.listFiles();
        if (inside != null) {
            for (File child : inside) delete(child);
        }
        file.delete();
    }

    /**
     * Writes a file to be shared into the cache, under a folder of this share's own.
     * Returns its {@code content://} address, or null if that did not work.
     */
    static String shareFile(long share, String name, byte[] bytes) {
        try {
            File root = shareRoot();
            forget(root);
            File folder = new File(root, Long.toString(share));
            folder.mkdirs();
            File file = new File(folder, new File(name).getName());
            try (OutputStream out = new FileOutputStream(file)) {
                out.write(bytes);
            }
            return new Uri.Builder().scheme("content").authority(authority())
                    .appendPath(folder.getName()).appendPath(file.getName()).build().toString();
        } catch (Exception error) {
            android.util.Log.w("sagui", "could not write a file to share", error);
            return null;
        }
    }

    private static String authority() {
        return context().getPackageName() + ".sagui";
    }

    static String share(String title, String text, String[] uris, String[] mimes) {
        try {
            Intent send = new Intent(uris.length > 1 ? Intent.ACTION_SEND_MULTIPLE
                    : Intent.ACTION_SEND);
            if (title != null) {
                send.putExtra(Intent.EXTRA_SUBJECT, title);
                send.putExtra(Intent.EXTRA_TITLE, title);
            }
            if (text != null) send.putExtra(Intent.EXTRA_TEXT, text);
            if (uris.length == 0) {
                send.setType("text/plain");
            } else {
                if (context().getPackageManager().resolveContentProvider(authority(), 0) == null) {
                    return "AndroidManifest.xml has no provider dev.sagui.android.SharedFiles with "
                            + "the authority " + authority();
                }
                ArrayList<Uri> files = new ArrayList<>();
                for (String uri : uris) files.add(Uri.parse(uri));
                if (files.size() == 1) send.putExtra(Intent.EXTRA_STREAM, files.get(0));
                else send.putParcelableArrayListExtra(Intent.EXTRA_STREAM, files);
                send.setType(common(mimes));
                // The chooser grants what the clip holds.
                ClipData clip = ClipData.newRawUri(null, files.get(0));
                for (int i = 1; i < files.size(); i++) {
                    clip.addItem(new ClipData.Item(files.get(i)));
                }
                send.setClipData(clip);
                send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            }
            Intent chooser = Intent.createChooser(send, title);
            Activity at = shownBy.get();
            if (at != null && !at.isDestroyed()) {
                at.startActivity(chooser);
            } else {
                context().startActivity(chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            }
            return null;
        } catch (Exception error) {
            return why(error);
        }
    }

    /** The narrowest type that covers all of them. */
    private static String common(String[] mimes) {
        String all = mimes[0];
        for (String mime : mimes) {
            if (mime.equals(all)) continue;
            int slash = all.indexOf('/') + 1;
            if (slash > 0 && mime.startsWith(all.substring(0, slash))) {
                all = all.substring(0, slash) + "*";
            } else {
                return "*/*";
            }
        }
        return all;
    }

    /** {@code kinds} are MIME types, and extensions with their dot. */
    static String pick(long ticket, String[] kinds, boolean multiple) {
        try {
            LinkedHashSet<String> types = new LinkedHashSet<>();
            for (String kind : kinds) {
                if (kind.startsWith(".")) {
                    kind = MimeTypeMap.getSingleton()
                            .getMimeTypeFromExtension(kind.substring(1).toLowerCase(java.util.Locale.ROOT));
                    // A type nobody knows: any file, rather than not the wanted one.
                    if (kind == null) kind = "*/*";
                }
                types.add(kind);
            }
            boolean images = !types.isEmpty();
            for (String type : types) images &= type.startsWith("image/");
            Intent intent;
            if (images && Build.VERSION.SDK_INT >= 33) {
                intent = new Intent(MediaStore.ACTION_PICK_IMAGES);
                if (types.size() == 1) intent.setType(types.iterator().next());
                else intent.setType("image/*");
                if (multiple) {
                    intent.putExtra(MediaStore.EXTRA_PICK_IMAGES_MAX, MediaStore.getPickImagesMaxLimit());
                }
            } else {
                intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType(types.size() == 1 ? types.iterator().next() : images ? "image/*" : "*/*");
                if (types.size() > 1) {
                    intent.putExtra(Intent.EXTRA_MIME_TYPES, types.toArray(new String[0]));
                }
                intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple);
            }
            start(intent, remember(ticket, null, -1));
            return null;
        } catch (Exception error) {
            return why(error);
        }
    }

    static String save(long ticket, String name, String mime, byte[] bytes) {
        try {
            Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType(mime.isEmpty() ? "application/octet-stream" : mime);
            intent.putExtra(Intent.EXTRA_TITLE, name);
            start(intent, remember(ticket, bytes, -1));
            return null;
        } catch (Exception error) {
            return why(error);
        }
    }

    private static void start(Intent intent, int code) {
        try {
            activity().startActivityForResult(intent, code);
        } catch (RuntimeException error) {
            pending.remove(code);
            throw error;
        }
    }

    /** The content of a picked file. Throws if it cannot be read any more. */
    static byte[] read(String uri) throws IOException {
        try (InputStream in = context().getContentResolver().openInputStream(Uri.parse(uri))) {
            ByteArrayOutputStream all = new ByteArrayOutputStream();
            byte[] part = new byte[64 * 1024];
            for (int n = in.read(part); n >= 0; n = in.read(part)) all.write(part, 0, n);
            return all.toByteArray();
        }
    }

    /**
     * A new intent closed whatever was over the activity, such as when the icon is
     * tapped while a file picker is open. Those never answer, so this does.
     */
    static void closedPickers() {
        for (int i = pending.size() - 1; i >= 0; i--) {
            if (pending.valueAt(i).permission < 0) {
                onActivityResult(pending.keyAt(i), Activity.RESULT_CANCELED, null);
            }
        }
    }

    /** Answers an activity result. Returns false if the request was not sagui's. */
    public static boolean onActivityResult(int code, int result, Intent data) {
        Pending request = pending.get(code);
        if (request == null || request.permission >= 0) return false;
        pending.remove(code);
        boolean chosen = result == Activity.RESULT_OK && data != null;
        if (request.bytes != null) {
            Uri to = chosen ? data.getData() : null;
            if (to == null) main.post(() -> saved(request.ticket, "cancelled"));
            else if (!foreign(to)) main.post(() -> saved(request.ticket, "not a place to save to"));
            else write(request, to);
            return true;
        }
        List<Uri> uris = new ArrayList<>();
        if (chosen) {
            ClipData clip = data.getClipData();
            if (clip != null) {
                for (int i = 0; i < clip.getItemCount(); i++) uris.add(clip.getItemAt(i).getUri());
            } else if (data.getData() != null) {
                uris.add(data.getData());
            }
        }
        uris.removeIf(uri -> !foreign(uri));
        // The other application answers for its files, and may take its time.
        ContentResolver resolver = context().getContentResolver();
        new Thread(() -> deliver(resolver, request.ticket, uris)).start();
        return true;
    }

    private static void write(Pending request, Uri to) {
        ContentResolver resolver = context().getContentResolver();
        // A document provider may be slow, or on the network.
        new Thread(() -> {
            String error = null;
            try (OutputStream out = resolver.openOutputStream(to, "wt")) {
                out.write(request.bytes);
            } catch (Exception failed) {
                error = why(failed);
                try {
                    DocumentsContract.deleteDocument(resolver, to);
                } catch (Exception ignored) {
                    // The half written file stays.
                }
            }
            String said = error;
            main.post(() -> saved(request.ticket, said));
        }).start();
    }

    private static void deliver(ContentResolver resolver, long ticket, List<Uri> uris) {
        String[] addresses = new String[uris.size()];
        String[] names = new String[uris.size()];
        String[] mimes = new String[uris.size()];
        long[] sizes = new long[uris.size()];
        for (int i = 0; i < uris.size(); i++) {
            Uri uri = uris.get(i);
            addresses[i] = uri.toString();
            names[i] = uri.getLastPathSegment() == null ? "file" : uri.getLastPathSegment();
            mimes[i] = "application/octet-stream";
            sizes[i] = -1;
            String[] columns = {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE};
            try (Cursor cursor = resolver.query(uri, columns, null, null, null)) {
                String mime = resolver.getType(uri);
                if (mime != null) mimes[i] = mime;
                if (cursor != null && cursor.moveToFirst()) {
                    if (!cursor.isNull(0)) names[i] = Sagui.whole(cursor.getString(0));
                    if (!cursor.isNull(1)) sizes[i] = cursor.getLong(1);
                }
            } catch (Exception ignored) {
                // The name from the address has to do.
            }
        }
        main.post(() -> picked(ticket, addresses, names, mimes, sizes));
    }

    private static String[] names(int permission) {
        switch (permission) {
            case CAMERA:
                return new String[] {Manifest.permission.CAMERA};
            case MICROPHONE:
                return new String[] {Manifest.permission.RECORD_AUDIO};
            case LOCATION:
                return new String[] {Manifest.permission.ACCESS_FINE_LOCATION,
                        Manifest.permission.ACCESS_COARSE_LOCATION};
            default:
                return new String[] {Manifest.permission.POST_NOTIFICATIONS};
        }
    }

    /** Those of the permission's names that the manifest declares. */
    private static String[] declared(int permission) {
        try {
            PackageInfo info = context().getPackageManager()
                    .getPackageInfo(context().getPackageName(), PackageManager.GET_PERMISSIONS);
            List<String> all = info.requestedPermissions == null ? new ArrayList<>()
                    : Arrays.asList(info.requestedPermissions);
            ArrayList<String> found = new ArrayList<>();
            for (String name : names(permission)) {
                if (all.contains(name)) found.add(name);
            }
            return found.toArray(new String[0]);
        } catch (PackageManager.NameNotFoundException error) {
            return new String[0];
        }
    }

    static int permission(int permission) {
        NotificationManager notifications =
                (NotificationManager) context().getSystemService(Context.NOTIFICATION_SERVICE);
        // Before Android 13 there is nothing to ask, only a switch in the settings.
        if (permission == NOTIFICATIONS && Build.VERSION.SDK_INT < 33) {
            return notifications.areNotificationsEnabled() ? GRANTED : DENIED;
        }
        String[] names = declared(permission);
        if (names.length == 0) return UNDECLARED;
        for (String name : names) {
            if (context().checkSelfPermission(name) == PackageManager.PERMISSION_GRANTED) {
                // Taken back later, the system asks again.
                for (String each : names) kept("refused." + each).delete();
                return permission != NOTIFICATIONS || notifications.areNotificationsEnabled()
                        ? GRANTED : DENIED;
            }
        }
        // The system does not say "for good"; refused before and now no reason to
        // explain means it. Without an activity there is no telling.
        Activity at = shownBy.get();
        if (at == null) return PROMPT;
        boolean refused = false;
        for (String name : names) {
            if (at.shouldShowRequestPermissionRationale(name)) return PROMPT;
            refused |= kept("refused." + name).exists();
        }
        return refused ? DENIED : PROMPT;
    }

    static String requestPermission(long ticket, int permission) {
        try {
            if (permission == NOTIFICATIONS && Build.VERSION.SDK_INT < 33) {
                int state = permission(permission);
                main.post(() -> permitted(ticket, state));
                return null;
            }
            String[] names = declared(permission);
            if (names.length == 0) return undeclared(permission);
            Activity activity = activity();
            int code = remember(ticket, null, permission);
            // Posted: the answer may come before this returns.
            main.post(() -> activity.requestPermissions(names, code));
            return null;
        } catch (Exception error) {
            return why(error);
        }
    }

    private static String undeclared(int permission) {
        return names(permission)[0] + " is not declared in AndroidManifest.xml";
    }

    /** Answers a permission request. Returns false if the request was not sagui's. */
    public static boolean onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        Pending request = pending.get(code);
        if (request == null || request.permission < 0) return false;
        pending.remove(code);
        // A dialog that was only dismissed gives no reason to explain, as before it
        // was shown. A real refusal does, the first time.
        Activity at = shownBy.get();
        for (String name : permissions) {
            if (at != null && at.shouldShowRequestPermissionRationale(name)) {
                try {
                    kept("refused." + name).createNewFile();
                } catch (IOException error) {
                    android.util.Log.w("sagui", "could not note a refusal", error);
                }
            }
        }
        int state = permission(request.permission);
        main.post(() -> permitted(request.ticket, state));
        return true;
    }

    static String notify(int id, String title, String body) {
        try {
            int state = permission(NOTIFICATIONS);
            if (state == UNDECLARED) return undeclared(NOTIFICATIONS);
            if (state != GRANTED) return "denied";
            Context at = context();
            NotificationManager manager =
                    (NotificationManager) at.getSystemService(Context.NOTIFICATION_SERVICE);
            CharSequence app = at.getApplicationInfo().loadLabel(at.getPackageManager());
            manager.createNotificationChannel(
                    new NotificationChannel(CHANNEL, app, NotificationManager.IMPORTANCE_DEFAULT));
            if (component == null) return "there is no activity";
            Intent open = new Intent().setComponent(component);
            open.putExtra(TAPPED, id);
            open.putExtra(SECRET, secret());
            open.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_CLEAR_TOP);
            PendingIntent tap = PendingIntent.getActivity(at, id, open,
                    PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
            Notification shown = new Notification.Builder(at, CHANNEL)
                    .setSmallIcon(icon())
                    .setContentTitle(title)
                    .setContentText(body)
                    .setStyle(new Notification.BigTextStyle().bigText(body))
                    .setContentIntent(tap)
                    .setAutoCancel(true)
                    .build();
            manager.notify(id, shown);
            return null;
        } catch (Exception error) {
            return why(error);
        }
    }

    /**
     * The drawable that the activity names in {@code dev.sagui.notificationIcon},
     * which should be white on nothing, or else the application's icon.
     */
    private static int icon() {
        try {
            ActivityInfo info = context().getPackageManager()
                    .getActivityInfo(component, PackageManager.GET_META_DATA);
            int named = info.metaData == null ? 0 : info.metaData.getInt("dev.sagui.notificationIcon");
            if (named != 0) return named;
        } catch (PackageManager.NameNotFoundException ignored) {
            // The application's icon.
        }
        int own = context().getApplicationInfo().icon;
        return own != 0 ? own : android.R.drawable.ic_dialog_info;
    }

    static String cancelNotification(int id) {
        try {
            ((NotificationManager) context().getSystemService(Context.NOTIFICATION_SERVICE)).cancel(id);
            return null;
        } catch (Exception error) {
            return why(error);
        }
    }

    /**
     * Looks for a tapped notification or a link to a page of the application in an intent
     * that started or reached the activity.
     */
    public static void onIntent(Intent intent) {
        if (intent == null) return;
        if (onLink(intent)) return;
        int id;
        try {
            // Any application may start this one, with anything in the intent.
            if (!intent.hasExtra(TAPPED) || !secret().equals(intent.getStringExtra(SECRET))) return;
            id = intent.getIntExtra(TAPPED, 0);
            intent.removeExtra(TAPPED);
        } catch (RuntimeException unreadable) {
            return;
        }
        // From the list of recent applications it is the old tap again.
        boolean old = (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0;
        if (!old) main.post(() -> tapped(id));
    }

    /** A link goes to {@code App::routes}; files that are opened are not links. */
    private static boolean onLink(Intent intent) {
        String url;
        try {
            Uri data = intent.getData();
            if (intent.hasExtra(TAPPED) || data == null
                    || !Intent.ACTION_VIEW.equals(intent.getAction())) {
                return false;
            }
            String scheme = data.getScheme();
            if (scheme == null || scheme.equals("content") || scheme.equals("file")) return false;
            url = data.toString();
        } catch (RuntimeException unreadable) {
            return false;
        }
        // From the list of recent applications it is the old link again.
        boolean old = (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0;
        if (!old) main.post(() -> opened(url));
        return true;
    }
}
