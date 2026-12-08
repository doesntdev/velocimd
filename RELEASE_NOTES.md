# Velocimd v0.1.8 — editor and viewer context menus

- In **Edit** or the editor side of **Split**, select text and right-click for **Copy**, **Copy as Plain Text**, **Bold**, **Italic**, **Strikethrough**, and **Inline Code**.
- All six heading levels are under **Heading**. The command formats the selected text, or the clicked line when nothing is selected. A partial-line selection moves onto its own Markdown heading line without changing the surrounding text. Formatting supports the normal Undo shortcut.
- In **View** or the preview side of **Split**, the matching right-click menu offers only **Copy** and **Copy as Plain Text**. Copy keeps Markdown when the visible selection can be matched to a unique source span, and otherwise copies the visible text. Plain-text copy always uses the rendered selection.
- The draft storage format and the native folder workflow are unchanged.

Native packages are unsigned. Use the checksums published with the corresponding release assets.

**Full changelog:** https://github.com/doesntdev/velocimd/compare/v0.1.7...v0.1.8
