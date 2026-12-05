# Manual checks for Herdr Colony

Run these after building the fork and after each rebase on upstream. They need a
person's real clicks, keys and pinches, so tests can't cover them.

Set up: `colony/bundle-macos --install`, start Code Colony, open Herdr Colony,
split a terminal with "Code Colony: open beside this pane".

1. **Click focuses the pane.** Click a terminal, then click the map. Press `0`:
   an overlay toggles. `HERDR_APP_HOME=~/.config/herdr-colony herdr-app status`
   shows the Code Colony pane as `focused_pane`.
2. **`pane.go` leaves the page.** With the map focused, press Cmd+Alt+Left:
   typing goes to the terminal.
3. **`pane.go` enters the page.** From the terminal, press Cmd+Alt+Right, then
   `0`: the overlay toggles without a click.
4. **Edit menu.** In Code Colony's search (Cmd+K), type text, then Cmd+A,
   Cmd+X, Cmd+Z, Shift+Cmd+Z: select, cut, undo, redo all work. In a terminal,
   Cmd+A still selects the screen, and the Edit menu's Undo, Redo and Cut are
   greyed out.
5. **Links.** A pull request link on a colonist card opens in the default
   browser, and the pane stays on the map.
6. **Pinch.** A trackpad pinch over the map zooms the map; the page itself
   never magnifies.
7. **Side by side.** Herdr.app and Herdr Colony run at once with their own
   windows; `~/.local/bin/herdr-app` still points at Herdr.app.
