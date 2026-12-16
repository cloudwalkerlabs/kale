package io.cloudwalkerlabs.reactive;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.DashPathEffect;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.view.View;

/**
 * Custom View whose {@link #onDraw} delegates to a Rust {@code Canvas} draw
 * callback and replays its encoded 2D drawing commands onto {@link Canvas}.
 */
public final class ReactiveCanvasView extends View {
    public static final int OP_SAVE = 1;
    public static final int OP_RESTORE = 2;
    public static final int OP_TRANSLATE = 3;
    public static final int OP_SCALE = 4;
    public static final int OP_ROTATE = 5;
    public static final int OP_CLIP_RECT = 6;
    public static final int OP_CLIP_PATH = 7;
    public static final int OP_DRAW_LINE = 8;
    public static final int OP_FILL_RECT = 9;
    public static final int OP_STROKE_RECT = 10;
    public static final int OP_FILL_ROUNDED_RECT = 11;
    public static final int OP_STROKE_ROUNDED_RECT = 12;
    public static final int OP_FILL_OVAL = 13;
    public static final int OP_STROKE_OVAL = 14;
    public static final int OP_FILL_PATH = 15;
    public static final int OP_STROKE_PATH = 16;

    public static final int SEG_MOVE_TO = 0;
    public static final int SEG_LINE_TO = 1;
    public static final int SEG_QUAD_TO = 2;
    public static final int SEG_CUBIC_TO = 3;
    public static final int SEG_CLOSE = 4;

    public long nativeHandle;

    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path path = new Path();
    private final RectF rect = new RectF();

    public ReactiveCanvasView(Context context) {
        super(context);
    }

    @Override
    protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        if (nativeHandle == 0) {
            return;
        }
        float density = getResources().getDisplayMetrics().density;
        if (density <= 0f) {
            density = 1f;
        }
        int checkpoint = canvas.save();
        canvas.scale(density, density);
        nativeDraw(nativeHandle, canvas, getWidth() / density, getHeight() / density);
        canvas.restoreToCount(checkpoint);
    }

    public void replay(Canvas canvas, int[] ints, float[] floats) {
        int ii = 0;
        int fi = 0;
        int saveDepth = 0;
        while (ii < ints.length) {
            int op = ints[ii++];
            switch (op) {
                case OP_SAVE:
                    saveDepth++;
                    canvas.save();
                    break;
                case OP_RESTORE:
                    if (saveDepth > 0) {
                        saveDepth--;
                        canvas.restore();
                    }
                    break;
                case OP_TRANSLATE:
                    canvas.translate(floats[fi++], floats[fi++]);
                    break;
                case OP_SCALE:
                    canvas.scale(floats[fi++], floats[fi++]);
                    break;
                case OP_ROTATE:
                    canvas.rotate((float) Math.toDegrees(floats[fi++]));
                    break;
                case OP_CLIP_RECT: {
                    float x = floats[fi++];
                    float y = floats[fi++];
                    float w = floats[fi++];
                    float h = floats[fi++];
                    canvas.clipRect(x, y, x + w, y + h);
                    break;
                }
                case OP_CLIP_PATH: {
                    int segCount = ints[ii++];
                    fi = buildPath(ints, ii, segCount, floats, fi);
                    ii += segCount;
                    canvas.clipPath(path);
                    break;
                }
                case OP_DRAW_LINE: {
                    int color = ints[ii++];
                    int cap = ints[ii++];
                    int join = ints[ii++];
                    int dashLen = ints[ii++];
                    float x1 = floats[fi++];
                    float y1 = floats[fi++];
                    float x2 = floats[fi++];
                    float y2 = floats[fi++];
                    fi = applyStroke(color, cap, join, dashLen, floats, fi);
                    if (dashLen >= 2) {
                        // Hardware-accelerated drawLine only honors Paint.setPathEffect
                        // starting at API 28; drawPath honors it across all supported APIs (26+).
                        path.rewind();
                        path.moveTo(x1, y1);
                        path.lineTo(x2, y2);
                        canvas.drawPath(path, paint);
                    } else {
                        canvas.drawLine(x1, y1, x2, y2, paint);
                    }
                    break;
                }
                case OP_FILL_RECT: {
                    applyFill(ints[ii++]);
                    float x = floats[fi++];
                    float y = floats[fi++];
                    float w = floats[fi++];
                    float h = floats[fi++];
                    canvas.drawRect(x, y, x + w, y + h, paint);
                    break;
                }
                case OP_STROKE_RECT: {
                    int color = ints[ii++];
                    int cap = ints[ii++];
                    int join = ints[ii++];
                    int dashLen = ints[ii++];
                    float x = floats[fi++];
                    float y = floats[fi++];
                    float w = floats[fi++];
                    float h = floats[fi++];
                    fi = applyStroke(color, cap, join, dashLen, floats, fi);
                    canvas.drawRect(x, y, x + w, y + h, paint);
                    break;
                }
                case OP_FILL_ROUNDED_RECT: {
                    applyFill(ints[ii++]);
                    float x = floats[fi++];
                    float y = floats[fi++];
                    float w = floats[fi++];
                    float h = floats[fi++];
                    float r = floats[fi++];
                    rect.set(x, y, x + w, y + h);
                    canvas.drawRoundRect(rect, r, r, paint);
                    break;
                }
                case OP_STROKE_ROUNDED_RECT: {
                    int color = ints[ii++];
                    int cap = ints[ii++];
                    int join = ints[ii++];
                    int dashLen = ints[ii++];
                    float x = floats[fi++];
                    float y = floats[fi++];
                    float w = floats[fi++];
                    float h = floats[fi++];
                    float r = floats[fi++];
                    fi = applyStroke(color, cap, join, dashLen, floats, fi);
                    rect.set(x, y, x + w, y + h);
                    canvas.drawRoundRect(rect, r, r, paint);
                    break;
                }
                case OP_FILL_OVAL: {
                    applyFill(ints[ii++]);
                    float x = floats[fi++];
                    float y = floats[fi++];
                    float w = floats[fi++];
                    float h = floats[fi++];
                    rect.set(x, y, x + w, y + h);
                    canvas.drawOval(rect, paint);
                    break;
                }
                case OP_STROKE_OVAL: {
                    int color = ints[ii++];
                    int cap = ints[ii++];
                    int join = ints[ii++];
                    int dashLen = ints[ii++];
                    float x = floats[fi++];
                    float y = floats[fi++];
                    float w = floats[fi++];
                    float h = floats[fi++];
                    fi = applyStroke(color, cap, join, dashLen, floats, fi);
                    rect.set(x, y, x + w, y + h);
                    canvas.drawOval(rect, paint);
                    break;
                }
                case OP_FILL_PATH: {
                    applyFill(ints[ii++]);
                    int segCount = ints[ii++];
                    fi = buildPath(ints, ii, segCount, floats, fi);
                    ii += segCount;
                    canvas.drawPath(path, paint);
                    break;
                }
                case OP_STROKE_PATH: {
                    int color = ints[ii++];
                    int cap = ints[ii++];
                    int join = ints[ii++];
                    int dashLen = ints[ii++];
                    int segCount = ints[ii++];
                    fi = buildPath(ints, ii, segCount, floats, fi);
                    ii += segCount;
                    fi = applyStroke(color, cap, join, dashLen, floats, fi);
                    canvas.drawPath(path, paint);
                    break;
                }
                default:
                    while (saveDepth > 0) {
                        saveDepth--;
                        canvas.restore();
                    }
                    return;
            }
        }
        while (saveDepth > 0) {
            saveDepth--;
            canvas.restore();
        }
    }

    private void applyFill(int argb) {
        paint.setStyle(Paint.Style.FILL);
        paint.setColor(argb);
        paint.setPathEffect(null);
    }

    private int applyStroke(int argb, int cap, int join, int dashLen, float[] floats, int fi) {
        paint.setStyle(Paint.Style.STROKE);
        paint.setColor(argb);
        paint.setStrokeWidth(floats[fi++]);
        paint.setStrokeMiter(floats[fi++]);
        paint.setStrokeCap(
                cap == 1 ? Paint.Cap.ROUND : (cap == 2 ? Paint.Cap.SQUARE : Paint.Cap.BUTT));
        paint.setStrokeJoin(
                join == 1 ? Paint.Join.ROUND : (join == 2 ? Paint.Join.BEVEL : Paint.Join.MITER));
        if (dashLen >= 2) {
            float[] intervals;
            if ((dashLen & 1) == 1) {
                intervals = new float[dashLen * 2];
                System.arraycopy(floats, fi, intervals, 0, dashLen);
                System.arraycopy(floats, fi, intervals, dashLen, dashLen);
            } else {
                intervals = new float[dashLen];
                System.arraycopy(floats, fi, intervals, 0, dashLen);
            }
            fi += dashLen;
            float phase = floats[fi++];
            paint.setPathEffect(new DashPathEffect(intervals, phase));
        } else {
            fi += dashLen;
            paint.setPathEffect(null);
        }
        return fi;
    }

    private int buildPath(int[] ints, int segStart, int segCount, float[] floats, int fi) {
        path.rewind();
        for (int i = 0; i < segCount; i++) {
            int seg = ints[segStart + i];
            switch (seg) {
                case SEG_MOVE_TO:
                    path.moveTo(floats[fi++], floats[fi++]);
                    break;
                case SEG_LINE_TO:
                    path.lineTo(floats[fi++], floats[fi++]);
                    break;
                case SEG_QUAD_TO:
                    path.quadTo(floats[fi++], floats[fi++], floats[fi++], floats[fi++]);
                    break;
                case SEG_CUBIC_TO:
                    path.cubicTo(
                            floats[fi++], floats[fi++],
                            floats[fi++], floats[fi++],
                            floats[fi++], floats[fi++]);
                    break;
                case SEG_CLOSE:
                    path.close();
                    break;
                default:
                    break;
            }
        }
        return fi;
    }

    private static native void nativeDraw(long handle, Canvas canvas, float widthDp, float heightDp);
}
