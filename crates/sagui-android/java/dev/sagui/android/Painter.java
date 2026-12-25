package dev.sagui.android;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.DashPathEffect;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RadialGradient;
import android.graphics.RectF;
import android.graphics.Shader;
import android.util.SparseArray;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

/** Replays the commands packed by encode.rs. Everything is in pixels. */
final class Painter {
    private static final Paint.Cap[] CAPS = {Paint.Cap.BUTT, Paint.Cap.ROUND, Paint.Cap.SQUARE};
    private static final Paint.Join[] JOINS = {Paint.Join.MITER, Paint.Join.ROUND, Paint.Join.BEVEL};

    private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint stroke = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint picture = new Paint(Paint.FILTER_BITMAP_FLAG);
    private final Paint text = Sagui.textPaint();
    private final Path path = new Path();
    private final RectF box = new RectF();
    private final SparseArray<Bitmap> images = new SparseArray<>();
    private char[] chars = new char[128];
    private int font = -1;
    private float size;
    private ByteBuffer in;

    Painter() {
        stroke.setStyle(Paint.Style.STROKE);
        stroke.setStrokeMiter(4);
    }

    /**
     * A frame drawn into memory, as red, green, blue and opacity. For the inspector, so
     * called from Rust in debug builds only.
     */
    static byte[] picture(ByteBuffer commands, int width, int height) {
        Bitmap bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
        new Painter().draw(new Canvas(bitmap), commands);
        byte[] bytes = new byte[width * height * 4];
        bitmap.copyPixelsToBuffer(ByteBuffer.wrap(bytes));
        bitmap.recycle();
        return bytes;
    }

    void draw(Canvas canvas, ByteBuffer commands) {
        in = commands.order(ByteOrder.nativeOrder());
        // Fonts may have been defined since.
        font = -1;
        while (true) {
            int op = in.getInt();
            switch (op) {
                case 0:
                    in = null;
                    return;
                case 1:
                    canvas.save();
                    canvas.clipRect(in.getFloat(), in.getFloat(), in.getFloat(), in.getFloat());
                    break;
                case 2:
                    canvas.restore();
                    break;
                case 3: {
                    readBox();
                    float radius = in.getFloat();
                    brush(fill);
                    box(canvas, radius, fill);
                    break;
                }
                case 4: {
                    readBox();
                    float radius = in.getFloat();
                    pen(in.getFloat(), 0, 0);
                    brush(stroke);
                    box(canvas, radius, stroke);
                    break;
                }
                case 5: {
                    float x0 = in.getFloat(), y0 = in.getFloat();
                    float x1 = in.getFloat(), y1 = in.getFloat();
                    pen(in.getFloat(), 1, 0);
                    color(stroke);
                    canvas.drawLine(x0, y0, x1, y1, stroke);
                    break;
                }
                case 6: {
                    float x = in.getFloat(), y = in.getFloat(), radius = in.getFloat();
                    color(fill);
                    canvas.drawCircle(x, y, radius, fill);
                    break;
                }
                case 7: {
                    float x = in.getFloat(), y = in.getFloat(), radius = in.getFloat();
                    pen(in.getFloat(), 0, 0);
                    color(stroke);
                    canvas.drawCircle(x, y, radius, stroke);
                    break;
                }
                case 8:
                    brush(fill);
                    readPath();
                    canvas.drawPath(path, fill);
                    break;
                case 9: {
                    brush(stroke);
                    pen(in.getFloat(), in.getInt(), in.getInt());
                    int count = in.getInt();
                    if (count > 0) {
                        float[] dashes = new float[count];
                        for (int i = 0; i < count; i++) dashes[i] = in.getFloat();
                        stroke.setPathEffect(new DashPathEffect(dashes, 0));
                    }
                    readPath();
                    canvas.drawPath(path, stroke);
                    if (count > 0) stroke.setPathEffect(null);
                    break;
                }
                case 10: {
                    Bitmap image = images.get(in.getInt());
                    readBox();
                    if (image != null) canvas.drawBitmap(image, null, box, picture);
                    break;
                }
                case 11:
                    text(canvas);
                    break;
                case 12: {
                    int id = in.getInt(), width = in.getInt(), height = in.getInt();
                    Bitmap image = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
                    image.copyPixelsFromBuffer(in);
                    images.put(id, image);
                    break;
                }
                case 13:
                    images.remove(in.getInt());
                    break;
                case 14: {
                    float sx = in.getFloat(), sy = in.getFloat();
                    canvas.scale(sx, sy, in.getFloat(), in.getFloat());
                    break;
                }
                default:
                    throw new IllegalStateException("Unknown drawing command " + op);
            }
        }
    }

    private void readBox() {
        box.set(in.getFloat(), in.getFloat(), in.getFloat(), in.getFloat());
    }

    private void box(Canvas canvas, float radius, Paint paint) {
        if (radius > 0) canvas.drawRoundRect(box, radius, radius, paint);
        else canvas.drawRect(box, paint);
    }

    private void pen(float width, int cap, int join) {
        stroke.setStrokeWidth(width);
        stroke.setStrokeCap(CAPS[cap]);
        stroke.setStrokeJoin(JOINS[join]);
    }

    private void color(Paint paint) {
        paint.setShader(null);
        paint.setColor(in.getInt());
    }

    private void brush(Paint paint) {
        int kind = in.getInt();
        if (kind == 0) {
            color(paint);
            return;
        }
        float a = in.getFloat(), b = in.getFloat(), c = in.getFloat();
        float d = kind == 1 ? in.getFloat() : 0;
        int count = in.getInt();
        float[] places = new float[count];
        int[] colors = new int[count];
        for (int i = 0; i < count; i++) places[i] = in.getFloat();
        for (int i = 0; i < count; i++) colors[i] = in.getInt();
        paint.setColor(0xff000000);
        paint.setShader(kind == 1
                ? new LinearGradient(a, b, c, d, colors, places, Shader.TileMode.CLAMP)
                : new RadialGradient(a, b, c, colors, places, Shader.TileMode.CLAMP));
    }

    private void readPath() {
        path.rewind();
        path.setFillType(in.getInt() == 1 ? Path.FillType.EVEN_ODD : Path.FillType.WINDING);
        for (int count = in.getInt(); count > 0; count--) {
            switch (in.getInt()) {
                case 0:
                    path.moveTo(in.getFloat(), in.getFloat());
                    break;
                case 1:
                    path.lineTo(in.getFloat(), in.getFloat());
                    break;
                case 2:
                    path.quadTo(in.getFloat(), in.getFloat(), in.getFloat(), in.getFloat());
                    break;
                case 3:
                    path.cubicTo(in.getFloat(), in.getFloat(), in.getFloat(), in.getFloat(),
                            in.getFloat(), in.getFloat());
                    break;
                default:
                    path.close();
            }
        }
    }

    private void text(Canvas canvas) {
        float x = in.getFloat(), baseline = in.getFloat();
        int id = in.getInt();
        float px = in.getFloat();
        if (id != font || px != size) {
            Sagui.fonts.get(id).apply(text, px);
            font = id;
            size = px;
        }
        text.setColor(in.getInt());
        int count = in.getInt();
        if (chars.length < count) chars = new char[count * 2];
        for (int i = 0; i < count; i += 2) {
            int pair = in.getInt();
            chars[i] = (char) pair;
            if (i + 1 < count) chars[i + 1] = (char) (pair >>> 16);
        }
        canvas.drawText(chars, 0, count, x, baseline, text);
    }
}
