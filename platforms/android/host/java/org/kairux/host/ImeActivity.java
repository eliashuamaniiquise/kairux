package org.kairux.host;

import android.app.NativeActivity;
import android.content.ClipData;
import android.content.ClipboardManager;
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

    // Clipboard bridge (M10.2): invoked from Rust through JNI on
    // the host dispatch thread. ClipboardManager access hops to
    // the main thread when called from elsewhere, bounded by a
    // latch timeout; payloads are never logged. Returns null /
    // false on any failure (best-effort platform contract).
    public String kairuxClipboardGetText() {
        if (Looper.myLooper() == Looper.getMainLooper()) {
            return clipboardGetTextOnMain();
        }
        final String[] result = new String[1];
        final java.util.concurrent.CountDownLatch latch =
            new java.util.concurrent.CountDownLatch(1);
        handler.post(() -> {
            try {
                result[0] = clipboardGetTextOnMain();
            } catch (Exception e) {
                result[0] = null;
            }
            latch.countDown();
        });
        try {
            if (!latch.await(2, java.util.concurrent.TimeUnit.SECONDS)) {
                return null;
            }
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return null;
        }
        return result[0];
    }

    private String clipboardGetTextOnMain() {
        try {
            ClipboardManager cm =
                (ClipboardManager) getSystemService(CLIPBOARD_SERVICE);
            if (cm == null) {
                return null;
            }
            ClipData clip = cm.getPrimaryClip();
            if (clip == null || clip.getItemCount() == 0) {
                return null;
            }
            CharSequence text = clip.getItemAt(0).coerceToText(this);
            return text == null ? null : text.toString();
        } catch (Exception e) {
            return null;
        }
    }

    public boolean kairuxClipboardSetText(String text) {
        if (text == null) {
            return false;
        }
        if (Looper.myLooper() == Looper.getMainLooper()) {
            return clipboardSetTextOnMain(text);
        }
        final boolean[] result = new boolean[1];
        final java.util.concurrent.CountDownLatch latch =
            new java.util.concurrent.CountDownLatch(1);
        handler.post(() -> {
            try {
                result[0] = clipboardSetTextOnMain(text);
            } catch (Exception e) {
                result[0] = false;
            }
            latch.countDown();
        });
        try {
            if (!latch.await(2, java.util.concurrent.TimeUnit.SECONDS)) {
                return false;
            }
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return false;
        }
        return result[0];
    }

    private boolean clipboardSetTextOnMain(String text) {
        try {
            ClipboardManager cm =
                (ClipboardManager) getSystemService(CLIPBOARD_SERVICE);
            if (cm == null) {
                return false;
            }
            cm.setPrimaryClip(ClipData.newPlainText("Kairux", text));
            return true;
        } catch (Exception e) {
            return false;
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

    // M07.1 appearance: report night-mode state to Rust so
    // ThemeMode::System resolves. Called on create (after
    // super, when the native host state is installed) and on
    // every configuration change (manifest declares uiMode).
    private void reportSystemAppearance(android.content.res.Configuration config) {
        boolean dark = (config.uiMode & android.content.res.Configuration.UI_MODE_NIGHT_MASK)
            == android.content.res.Configuration.UI_MODE_NIGHT_YES;
        ImeBridge.nativeReportSystemDark(dark);
    }

    @Override
    public void onConfigurationChanged(android.content.res.Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        reportSystemAppearance(newConfig);
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        reportSystemAppearance(getResources().getConfiguration());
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
        // Phase 07G: expose the Rust semantics tree as
        // virtual accessibility nodes on the decor view.
        try {
            android.view.View decor = getWindow().getDecorView();
            final SemanticsProvider provider = new SemanticsProvider(decor);
            decor.setAccessibilityDelegate(new android.view.View.AccessibilityDelegate() {
                @Override
                public android.view.accessibility.AccessibilityNodeProvider getAccessibilityNodeProvider(android.view.View host) {
                    return provider;
                }
            });
            decor.setImportantForAccessibility(android.view.View.IMPORTANT_FOR_ACCESSIBILITY_YES);
            editorView.setImportantForAccessibility(android.view.View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        } catch (Throwable ignored) {
        }
        handler.post(poll);
    }

    // Phase 07D: system Back goes to Rust first (IME ->
    // overlays -> navigation). Only when nothing consumes
    // it does the default activity finish run. With the
    // soft keyboard visible the system delivers Back to
    // the IME instead, which hides it before reaching us.
    //
    // M06.4.1 note: the framework OnBackPressedCallback /
    // dispatcher classes are not present in the public SDK
    // stub jars (verified against API 34/35 android.jar; they
    // ship with AndroidX), so this legacy override remains the
    // single dispatch entry — exactly one nativeBackPressed
    // call per Back press, no double dispatch. Predictive-back
    // support stays disabled until an AndroidX dependency is
    // acceptable; functional Back behavior is unaffected.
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

    // Phase 07G: report the system reduced-motion
    // preference (read-only: animator duration scale 0
    // means animations are disabled system-wide).
    @Override
    protected void onResume() {
        super.onResume();
        try {
            float scale = android.provider.Settings.Global.getFloat(
                    getContentResolver(),
                    android.provider.Settings.Global.ANIMATOR_DURATION_SCALE,
                    1.0f);
            ImeBridge.nativeSetReducedMotion(scale == 0.0f);
        } catch (Throwable ignored) {
        }
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus && editorView != null) {
            editorView.requestFocus();
        }
    }
    // Phase 07G: virtual accessibility node provider.
    // The Rust semantics tree (semantics_nodes collected
    // at render) is snapshotted over JNI as tab-separated
    // lines and exposed here as virtual nodes under the
    // decor view: TalkBack walks them in visual order and
    // its actions map back onto Runtime semantics actions
    // (activate/focus/toggle/set-value/increment), i.e.
    // the same paths as pointer and keyboard input.
    // The hierarchy is flat (every node hangs off the
    // root) — TalkBack linear navigation works by order;
    // nested parent/child structure is future work.

    private static final class SemNode {
        long id;
        String className;
        String label;
        String description;
        int left, top, right, bottom;
        int actions;
        boolean enabled;
        int checked;
        String valueText;
        String valueNumber;
    }

    private static java.util.List<SemNode> fetchSemantics() {
        java.util.List<SemNode> out = new java.util.ArrayList<>();
        try {
            String snapshot = ImeBridge.nativeGetSemanticsSnapshot();
            if (snapshot == null || snapshot.isEmpty()) return out;
            for (String line : snapshot.split("\n")) {
                if (line.isEmpty()) continue;
                String[] f = line.split("\t", -1);
                if (f.length < 10) continue;
                SemNode n = new SemNode();
                try {
                    n.id = Long.parseUnsignedLong(f[0]);
                } catch (NumberFormatException badId) {
                    continue;
                }
                n.className = f[1];
                n.label = f[2];
                n.description = f[3];
                String[] b = f[4].split(",");
                n.left = Integer.parseInt(b[0]);
                n.top = Integer.parseInt(b[1]);
                n.right = Integer.parseInt(b[2]);
                n.bottom = Integer.parseInt(b[3]);
                n.actions = Integer.parseInt(f[5]);
                n.enabled = "1".equals(f[6]);
                n.checked = Integer.parseInt(f[7]);
                n.valueText = f[8];
                n.valueNumber = f[9];
                out.add(n);
            }
        } catch (Throwable ignored) {
        }
        return out;
    }

    private final class SemanticsProvider extends android.view.accessibility.AccessibilityNodeProvider {
        private final android.view.View host;

        SemanticsProvider(android.view.View host) {
            this.host = host;
        }

        private android.view.accessibility.AccessibilityNodeInfo buildInfo(int virtualId, SemNode n) {
            android.view.accessibility.AccessibilityNodeInfo info =
                    android.view.accessibility.AccessibilityNodeInfo.obtain(host, virtualId);
            info.setPackageName(getPackageName());
            info.setClassName(n.className);
            info.setBoundsInScreen(new android.graphics.Rect(n.left, n.top, n.right, n.bottom));
            info.setBoundsInParent(new android.graphics.Rect(n.left, n.top, n.right, n.bottom));
            info.setVisibleToUser(true);
            info.setEnabled(n.enabled);
            if (!n.label.isEmpty()) {
                info.setText(n.label);
                info.setContentDescription(n.description.isEmpty() ? n.label : n.description);
            } else if (!n.description.isEmpty()) {
                info.setContentDescription(n.description);
            }
            if (n.actions != 0 && n.enabled) {
                if ((n.actions & 1) != 0 || (n.actions & 4) != 0) {
                    info.setClickable(true);
                    info.addAction(android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK);
                }
                if ((n.actions & 2) != 0) {
                    info.setFocusable(true);
                    info.addAction(android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction.ACTION_FOCUS);
                }
                if ((n.actions & 8) != 0) {
                    if ("android.widget.SeekBar".equals(n.className)) {
                        try {
                            float current = n.valueNumber.isEmpty() ? 0f : Float.parseFloat(n.valueNumber);
                            info.setRangeInfo(android.view.accessibility.AccessibilityNodeInfo.RangeInfo.obtain(
                                    android.view.accessibility.AccessibilityNodeInfo.RangeInfo.RANGE_TYPE_FLOAT,
                                    0f, 100f, current));
                        } catch (Throwable ignored) {
                        }
                        info.addAction(android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_PROGRESS);
                    } else {
                        info.setEditable(true);
                        info.addAction(android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_TEXT);
                    }
                }
                if ((n.actions & 16) != 0) {
                    info.addAction(android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD);
                }
                if ((n.actions & 32) != 0) {
                    info.addAction(android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD);
                }
            }
            if (n.checked >= 0) {
                info.setCheckable(true);
                info.setChecked(n.checked == 1);
            }
            info.setParent(host, virtualId);
            return info;
        }

        @Override
        public android.view.accessibility.AccessibilityNodeInfo createAccessibilityNodeInfo(int virtualViewId) {
            java.util.List<SemNode> nodes = fetchSemantics();
            if (virtualViewId == android.view.accessibility.AccessibilityNodeProvider.HOST_VIEW_ID) {
                android.view.accessibility.AccessibilityNodeInfo root =
                        android.view.accessibility.AccessibilityNodeInfo.obtain(host, 0);
                root.setPackageName(getPackageName());
                root.setClassName("android.widget.FrameLayout");
                root.setBoundsInScreen(new android.graphics.Rect(0, 0, host.getWidth(), host.getHeight()));
                root.setBoundsInParent(new android.graphics.Rect(0, 0, host.getWidth(), host.getHeight()));
                root.setVisibleToUser(true);
                for (int i = 0; i < nodes.size(); i++) {
                    root.addChild(host, i + 1);
                }
                return root;
            }
            int index = virtualViewId - 1;
            if (index < 0 || index >= nodes.size()) return null;
            return buildInfo(virtualViewId, nodes.get(index));
        }

        @Override
        public java.util.List<android.view.accessibility.AccessibilityNodeInfo> findAccessibilityNodeInfosByText(String text, int virtualViewId) {
            java.util.List<android.view.accessibility.AccessibilityNodeInfo> out = new java.util.ArrayList<>();
            java.util.List<SemNode> nodes = fetchSemantics();
            String needle = text == null ? "" : text.toLowerCase();
            for (int i = 0; i < nodes.size(); i++) {
                SemNode n = nodes.get(i);
                if (n.label.toLowerCase().contains(needle) || n.description.toLowerCase().contains(needle)) {
                    out.add(buildInfo(i + 1, n));
                }
            }
            return out;
        }

        @Override
        public boolean performAction(int virtualViewId, int action, android.os.Bundle arguments) {
            java.util.List<SemNode> nodes = fetchSemantics();
            int index = virtualViewId - 1;
            if (index < 0 || index >= nodes.size()) return false;
            SemNode n = nodes.get(index);
            if (!n.enabled) return false;
            try {
                if (action == android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK) {
                    return ImeBridge.nativePerformSemanticsAction(n.id, 1, null, 0f);
                }
                if (action == android.view.accessibility.AccessibilityNodeInfo.ACTION_FOCUS) {
                    return ImeBridge.nativePerformSemanticsAction(n.id, 2, null, 0f);
                }
                if (action == android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_PROGRESS.getId()) {
                    float v = arguments == null ? 0f : arguments.getFloat("androidx.action.ARGUMENT_PROGRESS_VALUE", 0f);
                    return ImeBridge.nativePerformSemanticsAction(n.id, 7, null, v);
                }
                if (action == android.view.accessibility.AccessibilityNodeInfo.ACTION_SET_TEXT) {
                    String t = arguments == null ? "" : String.valueOf(arguments.getCharSequence(android.view.accessibility.AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE));
                    return ImeBridge.nativePerformSemanticsAction(n.id, 6, t, 0f);
                }
                if (action == android.view.accessibility.AccessibilityNodeInfo.ACTION_SCROLL_FORWARD) {
                    return ImeBridge.nativePerformSemanticsAction(n.id, 4, null, 0f);
                }
                if (action == android.view.accessibility.AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD) {
                    return ImeBridge.nativePerformSemanticsAction(n.id, 5, null, 0f);
                }
            } catch (Throwable ignored) {
            }
            return false;
        }
    }

}
