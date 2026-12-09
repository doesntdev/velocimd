# Velocimd v0.1.9 — workspace and scrolling fixes

- Closing a folder tab saves its open edits and returns to the previous folder and document. If saving fails, the folder stays open. Closing the last folder keeps the blank editor and preview panes, with **Open Folder** available inside them.
- The active document’s folder stays highlighted, the close control sits inside its tab, and the folder and command bars align with the document panes. The version is shown above the folder bar.
- In Split, scrolling the preview by wheel or scrollbar moves the editor. Dragging a text selection past the editor’s top or bottom scrolls and extends the selection.
- Native autosave batches rapid edits, and offscreen preview work no longer forces unnecessary repaints.

Native packages are unsigned. Use the checksums published with the corresponding release assets.

**Full changelog:** https://github.com/doesntdev/velocimd/compare/v0.1.8...v0.1.9
