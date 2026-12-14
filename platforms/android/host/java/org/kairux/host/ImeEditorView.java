package org.kairux.host;

import android.content.Context;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

public class ImeEditorView extends View {
    private final ImeBridge bridge;
    public ImeEditorView(Context context) {
        super(context);
        bridge = new ImeBridge();
        setFocusable(true);
        setFocusableInTouchMode(true);
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return bridge.isTextEditorActive();
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo outAttrs) {
        if (!bridge.isTextEditorActive()) return null;
        if (bridge.isMultilineEditor()) {
            // Multiline field: Enter inserts a line break
            // (the IME commits "\n" text) instead of an
            // editor action.
            outAttrs.inputType = android.text.InputType.TYPE_CLASS_TEXT
                    | android.text.InputType.TYPE_TEXT_FLAG_MULTI_LINE;
            outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_ACTION_NONE;
        } else {
            outAttrs.inputType = android.text.InputType.TYPE_CLASS_TEXT;
            outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_ACTION_DONE;
        }
        int[] sel = bridge.getSelectionUtf16();
        outAttrs.initialSelStart = sel[0];
        outAttrs.initialSelEnd = sel[1];
        bridge.sessionChanged(); // mark current
        return new ImeConnection(this, true, bridge);
    }

    public ImeBridge getBridge() { return bridge; }

    public void restartInputIfNeeded() {
        if (bridge.sessionChanged()) {
            InputMethodManager imm = (InputMethodManager) getContext().getSystemService(Context.INPUT_METHOD_SERVICE);
            if (imm != null) imm.restartInput(this);
        }
    }
}
