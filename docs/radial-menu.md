# Radial menus

English | [Українська](uk/radial-menu.md)

A radial menu is an overlay of the Omarchy shell (plugin `henaniomu.radial`, sources in `plugin/henaniomu.radial/`).
The daemon owns the mouse, the plugin draws the menu and runs the chosen action.

## Flow
1. **Press** of a button bound with `type = "radial"`: the daemon runs `omarchy-shell shell summon henaniomu.radial '{"cmd":"open","menu":"actions","tick":"...","choose":"..."}'`.
2. The plugin reads the cursor position (`hyprctl cursorpos`) and shows the menu around it; moving the mouse highlights the sector in that direction
   (a dead zone in the middle selects nothing). Each change of sector vibrates the mouse (`tick`).
3. **Release**: the daemon sends `{"cmd":"commit"}`. The plugin runs the highlighted item (vibrating with `choose`), warps the cursor back to where it started,
   and closes. Releasing in the centre cancels. A safety timer closes a menu whose release was lost after 20 s.

Other payloads: `{"cmd":"cancel"}`. Requests are serialised in the daemon so a quick tap cannot deliver "commit" before "open".

## Menus (`menus.json`)
```json
{
  "tick": "sharp_state_change", "choose": "completed",
  "actions": {
    "title": "Actions",
    "items": [
      { "id": "copy", "label": "Copy", "icon": "f018f", "exec": ["hw-keys", "copy"] },
      { "id": "close", "label": "Close window", "icon": "f05ad",
        "exec": ["hyprctl", "dispatch", "hl.dsp.window.close()"],
        "confirm": true, "danger": true, "confirmText": "Close the active window?" }
    ]
  },
  "switcher": { "title": "Switcher", "type": "switcher", "workspaces": 5, "apps": 8 }
}
```
- `icon` is a Material Design glyph codepoint of the Nerd Font; `exec` is an argv array (no shell); `confirm` shows a confirmation card; `danger` colours it red.
- The confirmation card closes without doing anything after 5 s, on Cancel, or on `Esc`.
- `switcher` builds two rings from `hyprctl`: the workspaces of the focused monitor's block (with window counts) and the most recent windows with app icons.
- `tick` / `choose` at the top are defaults; the values sent by the daemon (from the config) win, and an empty string means no vibration.
- The default `actions` menu also opens the Omarchy clipboard history and emoji pickers (`omarchy.clipboard`, `omarchy.emojis`) and takes a screenshot (`omarchy capture screenshot`).

## `hw-keys`
`scripts/hw-keys copy|paste|cut|selectall` sends the key combination through Hyprland (`send_key_state`): `Ctrl+Shift+C/V` in terminals (windows tagged `terminal`),
`Ctrl+C/V` elsewhere, so copying in a terminal can never interrupt a running process.

## Manual test
```bash
omarchy-shell shell summon henaniomu.radial '{"cmd":"open","menu":"actions"}'
omarchy-shell shell summon henaniomu.radial '{"cmd":"cancel"}'
```
The shell does not reload changed QML by itself reliably; after editing the plugin run `omarchy restart shell` (the installer does it when files change).
