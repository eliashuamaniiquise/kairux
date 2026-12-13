package org.kairux.host;

import android.app.NativeActivity;
import android.os.Bundle;
import android.view.Choreographer;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.os.Handler;
import android.os.Looper;

/** NativeActivity con una View enfocada que actúa como cliente IME.
 *  La lógica de edición/render vive en Rust; esta capa solo reenvía. */
public class ImeActivity extends NativeActivity {
    private ImeEditorView editorView;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private boolean lastActive = false;
    private long lastSession = Long.MIN_VALUE;
    private long lastGeneration = Long.MIN_VALUE;
    private boolean framePending;
    private static native void nativeFrame();
    private static native void nativePollLiveText();

    private final Choreographer.FrameCallback frameCallback = time -> {
        framePending = false;
        nativeFrame();
    };

    // Llamado por el host en el hilo de la actividad; el layout y el
    // rasterizado siguen ejecutándose en Rust.
    // Callable from any thread (Phase 07E worker wake):
    // Choreographer requires a Looper, so hop to the main
    // handler first; on the main thread this still posts
    // before the next vsync in practice.
    private void requestKairuxFrame() {
        handler.post(this::requestKairuxFrameOnMain);
    }

    private void requestKairuxFrameOnMain() {
        if (!framePending) {
            framePending = true;
            Choreographer.getInstance().postFrameCallback(frameCallback);
        }
    }

    private final Runnable poll = new Runnable() {
        @Override public void run() {
            try {
                if (editorView != null) {
                    nativePollLiveText();
                    boolean active = editorView.getBridge().isTextEditorActive();
                    long[] sg = editorView.getBridge().getImeSession();
                    boolean sessionChanged = (sg[0] != lastSession || sg[1] != lastGeneration);
                    if (active && (!lastActive || sessionChanged)) {
                        lastActive = true;
                        lastSession = sg[0];
                        lastGeneration = sg[1];
                        editorView.requestFocus();
                        android.view.inputmethod.InputMethodManager imm =
                            (android.view.inputmethod.InputMethodManager)
                                getSystemService(INPUT_METHOD_SERVICE);
                        if (imm != null) {
                            if (sessionChanged) imm.restartInput(editorView);
                            imm.showSoftInput(editorView, android.view.inputmethod.InputMethodManager.SHOW_IMPLICIT);
                        }
                    } else if (!active && lastActive) {
                        lastActive = false;
                        android.view.inputmethod.InputMethodManager imm =
                            (android.view.inputmethod.InputMethodManager)
                                getSystemService(INPUT_METHOD_SERVICE);
                        if (imm != null) imm.hideSoftInputFromWindow(editorView.getWindowToken(), 0);
                    }
                }
            } catch (Throwable ignored) {
            }
            handler.postDelayed(this, 120);
        }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        editorView = new ImeEditorView(this);
        FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(1, 1);
        editorView.setLayoutParams(lp);
        editorView.setFocusable(true);
        editorView.setFocusableInTouchMode(true);
        editorView.setAlpha(0f);
        try {
            ViewGroup content = (ViewGroup) getWindow().getDecorView();
            content.addView(editorView);
        } catch (Throwable ignored) {
        }
        editorView.requestFocus();
        handler.post(poll);
    }

    // Phase 07D: system Back goes to Rust first (IME ->
    // overlays -> navigation). Only when nothing consumes
    // it does the default activity finish run. With the
    // soft keyboard visible the system delivers Back to
    // the IME instead, which hides it before reaching us.
    @Override
    public void onBackPressed() {
        boolean consumed = false;
        try {
            consumed = ImeBridge.nativeBackPressed();
        } catch (Throwable ignored) {
        }
        if (!consumed) {
            super.onBackPressed();
        }
    }

    @Override
    protected void onDestroy() {
        handler.removeCallbacks(poll);
        Choreographer.getInstance().removeFrameCallback(frameCallback);
        super.onDestroy();
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus && editorView != null) {
            editorView.requestFocus();
        }
    }
}
