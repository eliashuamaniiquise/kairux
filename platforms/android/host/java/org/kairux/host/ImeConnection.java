package org.kairux.host;

import android.os.Bundle;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.CompletionInfo;
import android.view.inputmethod.CorrectionInfo;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;
import android.view.inputmethod.InputMethodManager;
import android.content.Context;

public class ImeConnection extends BaseInputConnection {
    private final ImeBridge bridge;
    private final ImeEditorView view;
    private int batchDepth = 0;

    public ImeConnection(ImeEditorView targetView, boolean fullEditor, ImeBridge bridge) {
        super(targetView, fullEditor);
        this.view = targetView;
        this.bridge = bridge;
    }

    private void notifySelectionChanged() {
        try {
            int[] sel = bridge.getSelectionUtf16();
            InputMethodManager imm = (InputMethodManager) view.getContext().getSystemService(Context.INPUT_METHOD_SERVICE);
            if (imm != null) {
                imm.updateSelection(view, sel[0], sel[1], -1, -1);
            }
        } catch (Throwable ignored) {}
    }

    @Override
    public CharSequence getTextBeforeCursor(int n, int flags) {
        String s = bridge.getTextBeforeCursor(n, flags);
        return s == null ? null : s;
    }

    @Override
    public CharSequence getTextAfterCursor(int n, int flags) {
        String s = bridge.getTextAfterCursor(n, flags);
        return s == null ? null : s;
    }

    @Override
    public CharSequence getSelectedText(int flags) {
        String s = bridge.getSelectedText(flags);
        return s == null ? null : s;
    }

    @Override
    public int getCursorCapsMode(int reqModes) {
        return 0;
    }

    @Override
    public ExtractedText getExtractedText(ExtractedTextRequest request, int flags) {
        int[] sel = bridge.getSelectionUtf16();
        String before = bridge.getTextBeforeCursor(10000, 0);
        String selected = bridge.getSelectedText(0);
        String after = bridge.getTextAfterCursor(10000, 0);
        StringBuilder sb = new StringBuilder();
        if (before != null) sb.append(before);
        int start = sb.length();
        if (selected != null) sb.append(selected);
        int end = sb.length();
        if (after != null) sb.append(after);
        ExtractedText et = new ExtractedText();
        et.text = sb.toString();
        et.startOffset = 0;
        et.partialStartOffset = -1;
        et.partialEndOffset = -1;
        et.selectionStart = start;
        et.selectionEnd = end;
        et.flags = 0;
        return et;
    }

    @Override
    public boolean commitText(CharSequence text, int newCursorPosition) {
        boolean ok = bridge.commitText(text == null ? "" : text.toString(), newCursorPosition);
        notifySelectionChanged();
        return ok;
    }

    @Override
    public boolean setComposingText(CharSequence text, int newCursorPosition) {
        boolean ok = bridge.setComposingText(text == null ? "" : text.toString(), newCursorPosition);
        notifySelectionChanged();
        return ok;
    }

    @Override
    public boolean finishComposingText() {
        boolean ok = bridge.finishComposingText();
        notifySelectionChanged();
        return ok;
    }

    @Override
    public boolean setComposingRegion(int start, int end) {
        boolean ok = bridge.setComposingRegion(start, end);
        notifySelectionChanged();
        return ok;
    }

    @Override
    public boolean setSelection(int start, int end) {
        boolean ok = bridge.setSelection(start, end);
        notifySelectionChanged();
        return ok;
    }

    @Override
    public boolean deleteSurroundingText(int beforeLength, int afterLength) {
        boolean ok = bridge.deleteSurroundingText(beforeLength, afterLength);
        notifySelectionChanged();
        return ok;
    }

    @Override
    public boolean deleteSurroundingTextInCodePoints(int beforeLength, int afterLength) {
        boolean ok = bridge.deleteSurroundingTextInCodePoints(beforeLength, afterLength);
        notifySelectionChanged();
        return ok;
    }

    @Override
    public boolean beginBatchEdit() {
        batchDepth++;
        return true;
    }

    @Override
    public boolean endBatchEdit() {
        if (batchDepth > 0) batchDepth--;
        notifySelectionChanged();
        return batchDepth > 0;
    }

    @Override
    public boolean sendKeyEvent(KeyEvent event) {
        if (event == null) return false;
        boolean ok = bridge.sendKeyEvent(event.getAction(), event.getKeyCode());
        notifySelectionChanged();
        return ok;
    }

    @Override
    public boolean performEditorAction(int editorAction) {
        boolean ok = bridge.performEditorAction(editorAction);
        return ok;
    }

    @Override
    public boolean commitCompletion(CompletionInfo text) { return false; }
    @Override
    public boolean commitCorrection(CorrectionInfo correctionInfo) { return false; }

    @Override
    public void closeConnection() {
        super.closeConnection();
        bridge.closeConnection();
    }

    @Override
    public boolean requestCursorUpdates(int cursorUpdateMode) {
        return false;
    }
}
