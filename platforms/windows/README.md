# Windows host — native input validation (WIN-01)

The Windows host translates Win32 keyboard/IME messages
into the Runtime contract (see
`docs/modernization/input-contract.md` and
`platforms/windows/input.rs`). Cross-compilation from
Linux (`x86_64-pc-windows-gnu`) verifies the code but is
**not** physical Windows acceptance. This procedure is
for the Windows user with a real keyboard.

## Build and run

On Windows (MSVC toolchain) or cross-built from Linux:

```sh
cargo build --release --manifest-path dashboard/Cargo.toml --target x86_64-pc-windows-gnu
# run target/x86_64-pc-windows-gnu/release/dashboard.exe
```

Any existing example with a `TextField` works; the
dashboard is the reference (Projects search is
single-line; the project form Description is multiline).

## Checklist

1. **Typing.** Click the search field; type plain text,
   digits and punctuation. Text appears once per press
   (no duplicates, no missing `WM_CHAR` characters).
2. **Spanish layout / dead keys.** With a Spanish
   layout, press dead acute then `a`: expect `á`.
   Press `ñ`, `¡`, `¿` directly.
3. **AltGr.** With a European layout, AltGr+`E`/`2`/`Q`
   produce `€`/`@`/`\` as text — not shortcuts and not
   dead keys.
4. **Control keys.** Backspace/Delete erase (selection
   first when selected); arrows move (Shift extends);
   Home/End jump; Enter submits single-line fields and
   inserts a newline in Description; Tab/Shift+Tab move
   focus; Escape closes dialogs.
5. **Clipboard.** Type text, Ctrl+A, Ctrl+C; paste into
   Notepad (expect `CF_UNICODETEXT` text). Ctrl+X cuts
   (readonly fields refuse the cut), Ctrl+V pastes back.
   Hold a key down: repeats keep inserting.
6. **System shortcuts.** Alt+F4 closes the window;
   Alt+Space opens the system menu; Win+R still opens
   Run (nothing swallowed).
7. **Supplementary characters.** Insert an emoji (e.g.
   via the Windows emoji panel `Win+.` — note: the panel
   path exercises IME commit, see limitations) or paste
   one and delete it backward: deletion removes the
   whole character, never half a surrogate pair.
8. **Focus loss.** Alt+Tab away and back: typing still
   lands in the previously focused field; no stuck
   modifiers (Shift/Ctrl state follows the physical
   keys on the next press).

## Known limitations (explicit)

- **IME composition display is deferred.** Committed
  result strings (`GCS_RESULTSTR`) are inserted, but
  in-progress composition (preedit) is not rendered and
  candidate-window positioning is not implemented.
  CJK IME input therefore commits correctly only at
  confirmation time.
- `WM_UNICHAR` is intentionally swallowed in favor of
  the `WM_CHAR` UTF-16 path (supplementary characters
  arrive as surrogate pairs). If a future Windows
  version changes that ordering, step 1/7 above will
  show it immediately.
- Insert key has no Runtime `KeyCode` yet (consumed
  silently).
- Clipboard formats beyond `CF_UNICODETEXT` (images,
  files, HTML) are out of scope by design.

## Distribution note

Applications built against the pinned distribution
revision (`d181655`, see `release.toml`) do **not**
contain this correction. A Windows application needs a
framework revision containing WIN-01 (post-`0fd3ff1`)
after publication; the pin update is a separate
owner-approved step.
