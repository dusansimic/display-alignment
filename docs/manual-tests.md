# Manual tests

These tests need a real GNOME session with 2 or more displays. CI cannot do them, because it has no GNOME Shell and no displays. They replace the VM tests (L3), which were dropped on 2026-12-20.

Reference machine: ThinkPad X13 Gen 4 AMD with the dock (DP-7, DP-9, eDP-1).

The "Phase" column tells when a test can run. A test is "not yet" until that phase is merged.

## Before each test run

1. Connect the dock and all external displays.
2. Write down the layout: `mise run dump > /tmp/before.txt`.
3. Install the build that you test. Use one of these:
   - From the source tree: `mise run dev`.
   - From the CI artifact: download `display-alignment-devel-x86_64.flatpak` from the CI run, then `flatpak install --user ./display-alignment-devel-x86_64.flatpak`.
4. If a test fails, keep `/tmp/before.txt`, run `mise run dump > /tmp/after.txt`, and add both files to the report.

## Tests

### A. Start-up (P1)

| ID | Step | Expected result |
| --- | --- | --- |
| A1 | Start the app. | One window with a header bar opens. No error dialog. |
| A2 | Run `flatpak run me.dusansimic.DisplayAlignment.Devel --version`. | It prints a version. In a tagged build, it is the tag without `v`. |
| A3 | Open the main menu (the button on the right of the header bar, or F10) and choose "About Display Alignment". | The About dialog shows the app icon, the name, the developer "Dušan Simić" and the version (the same as in A2). "Legal" names the BSD-2-Clause license, "Report an Issue" opens https://github.com/dusansimic/display-alignment/issues, and the copyright is "© 2026 Dušan Simić". |
| A4 | Close the app. Run it from the terminal and look at the output. | No `CRITICAL` or `WARNING` lines. |
| A5 | Press Ctrl+? (or main menu > "Keyboard Shortcuts"). | A shortcuts dialog lists the general shortcuts, the preview keys and the overlay keys. Esc closes it. |
| A6 | Press F5 (and Ctrl+R) with the window focused. | The displays reload, the refresh button is busy for a moment. Ctrl+W closes the window, Ctrl+Q quits the app. |
| A7 | Look at the app icon in the Activities overview, the dock and the About dialog. | The new icon shows two displays with a line across both. The symbolic icon is clear at 16 px in a light and a dark panel. |

### B. Main window (P3)

| ID | Step | Expected result |
| --- | --- | --- |
| B1 | Look at the layout preview. | It shows 3 displays in the same order and at the same positions as GNOME Settings > Displays. |
| B2 | Click a display in the preview. | It becomes the display to align (target). |
| B3 | Select the reference display in the drop-down. Then select the same display as target and as reference. | The preview shows the reference in blue. If both drop-downs show the same display, the banner says to select two different displays and "Start Alignment" is disabled. Clicking the reference display in the preview swaps the two instead. |
| B4 | Disconnect one external display while the window is open. | The preview updates. Nothing crashes. |
| B5 | Connect it again. | The preview updates. The connector name can change (for example DP-7 to DP-8). The app still works. |
| B6 | Start the app. Use only the keyboard: Tab until the preview has the focus (it has it at start), then press the arrow keys. | A ring in the text color moves from display to display in the direction of the key (nearest display in that direction). Enter or Space makes the display under the ring the one to align. A click on a display still does the same. |
| B7 | Press Tab repeatedly through the window. | The focus goes: refresh, main menu, preview, "Undo" (when shown), the two drop-downs, "Start Alignment". It never gets lost or stuck, and every stop has a visible focus ring. |
| B8 | Turn on high contrast (Settings > Accessibility > High Contrast), then look at the preview. | Displays have thicker borders and a stronger fill, the blue (reference) and orange (display to align) stay distinct, and grey displays have a clear outline. |
| B9 | Change the system accent color (Settings > Appearance) to orange and to blue. | The window chrome follows (Start button, focus rings). The preview keeps blue for the reference and orange for the display to align. |
| B10 | Turn on a screen reader (Orca) and focus the preview. | It reads "Layout of the connected displays", then the display under the ring: number, name, connector, size, position and role ("Display to align" / "Reference display"). |

### C. Overlays (P4)

| ID | Step | Expected result |
| --- | --- | --- |
| C1 | Start the alignment. | The reference display shows one horizontal and one vertical line. The target display shows 4 edge boxes. Other displays show nothing. |
| C2 | Look at the edge boxes. | A box that cannot give a valid layout is grey. The other boxes are active. |
| C3 | Move the pointer over an active box on a left or right edge. | A horizontal guide line shows and follows the pointer up and down. |
| C4 | Move the pointer over an active box on a top or bottom edge. | A vertical guide line shows and follows the pointer left and right. |
| C5 | Move the pointer over a grey box. | No guide line shows. |
| C6 | Use the arrow keys while a guide line shows. | The line moves in small steps. |
| C7 | Press Esc. | All overlays close. The layout does not change (compare with `mise run dump`). |
| C8 | Start the alignment with the pointer already on the target display. | The overlays work at once, with no need to move the pointer first. |
| C9 | Look at the reference display. Move the pointer over the blue horizontal line (for a left or right neighbor). | The pointer becomes a vertical resize arrow. The other (vertical) blue line is dimmer, because it does not count for this layout. |
| C10 | Drag the blue line up or down. | The line follows the pointer. A pill next to it shows `y = N px · Home to reset`. |
| C11 | Hover the blue line and turn the mouse wheel. Hold Shift. | The line moves by 1 px per step (10 px with Shift). |
| C12 | Press Tab. | The card of the reference display is bright and the card of the other display is dimmed (the arrow keys now move the reference line). The up and down keys move the blue line by 1 px (10 px with Shift). |
| C13 | Press Home. | The blue line goes back to the center of the reference display and the pill goes away. |
| C14 | Press Tab again. | The target card is bright again. The arrow keys move the orange guide line. |
| C15 | Do the whole flow with the keyboard only: Tab to "Start Alignment", Enter, arrow keys, Tab, arrow keys (reference line), Tab, Enter. | The overlays open, both lines move, Enter applies, the overlays close and the focus is back on "Start Alignment". |
| C16 | Turn on high contrast and start the alignment. | The lines are 4 px thick instead of 2 px, the dark layer is almost opaque, and the cards have a white outline. |
| C17 | Turn on a screen reader and start the alignment. | The focus is on the overlay of the target display. It reads the title, what the overlay is for and the position of the lines. |

A click or Enter on the target overlay closes the overlays and applies the change (group D). Arrow keys move the line of the display with the bright card (the target first). Tab or the pointer (hover in a box of the target, a drag of the reference line) changes it, so the keys do not depend on which overlay has the keyboard focus. The mouse wheel works on the display under the pointer.

Debug builds (`Devel` profile) accept `DA_START_ALIGNMENT=<target>,<reference>` (connector names, for example `Meta-1,Meta-2`). The overlays then open right after the first state load, without a click on "Start Alignment", and the window shows the same two displays as selected. The headless checks use it. Never use it on a live session without being ready to press Esc.

### D. Apply (P5)

| ID | Step | Expected result |
| --- | --- | --- |
| D1 | Put the guide line where it meets the reference line on the other display, then click. | The overlays close. The displays move. The toast "Displays aligned" shows, and the row "Last change" shows the old and new position with an Undo button. The "Keep these display settings?" dialog shows on the display under the pointer. |
| D2 | Click "Keep Changes". | The new layout stays. |
| D3 | Log out and log in again. | The new layout is still there. |
| D4 | Do D1 again, then click "Revert Settings". | The old layout comes back. The window updates: the row says "Change was reverted" and Undo is gone. |
| D5 | Do D1 again, then wait 20 s without a click. | The old layout comes back. The row says "Change was reverted" and Undo is gone. |
| D6 | After D2, use the app's Undo. | The old layout comes back, with the same dialog. The row goes and the toast "Previous layout restored" shows. |
| D7 | Physical check: drag a window slowly across the border between the 2 displays at the height that you aligned. | The window edge does not jump up or down at the border. |
| D8 | Do the same check far above or below that height. | A small jump is acceptable, because the displays have different pixel density. |
| D9 | Do D1 with the blue reference line moved to a height that you choose (for example the height of the taskbar), and put the orange line at the same visual height on the other display. Then do D7 at that height. | The window edge does not jump at the border at that height. The row "Last change" shows the new position. |
| D10 | Do D1 with the blue line at the center (do not touch it). | The result is the same as before this feature: both lines are at the center of the reference display. |

### E. Special cases (P5, P6)

| ID | Step | Expected result |
| --- | --- | --- |
| E1 | Turn on fractional scaling: `gsettings set org.gnome.mutter experimental-features "['scale-monitor-framebuffer']"`, log out and in, set eDP-1 to 125 %. Then do D1 with eDP-1 as target. | The guide lines are sharp. The result is correct at the aligned height. |
| E2 | Undo E1: set 100 %, then `gsettings reset org.gnome.mutter experimental-features`. | The session is as before. |
| E3 | Mirror 2 displays in GNOME Settings, then start the app. | The mirrored pair shows as one display. Alignment works or the app shows a clear message. |
| E4 | Disconnect the target display while the overlays show. | The overlays close. The app shows a message. The layout does not change. |
| E5 | Start the app with only the laptop display. | The app shows that it needs 2 or more displays. |
| E6 | Align a display that is above or below the reference (top or bottom edge box). | The result is correct, like D1. |

### F. Look and feel (P6)

| ID | Step | Expected result |
| --- | --- | --- |
| F1 | Switch the system to the dark style, then to the light style, with the window open. | The window and the preview change at once, including the colors of the preview. |
| F2 | Turn on high contrast, then the dark style. | Same as B8, in both styles. |
| F3 | Open the shortcuts dialog, the About dialog and the main menu with the keyboard (Ctrl+?, F10 and Enter on "About"). | Each opens, can be used with Tab and the arrow keys and closes with Esc. The focus goes back to the window. |

## Report

Copy this table into the PR or the issue. Use Pass, Fail or Skip.

| ID | Result | Notes |
| --- | --- | --- |
| A1 | | |

For each Fail, write what you saw and add `/tmp/before.txt` and `/tmp/after.txt`.

## When to run

- After a phase is merged: the tests of that phase.
- Before each stable tag `vX.Y.Z`: all tests that are not "not yet".
- Before an rc tag `vX.Y.Z-rc.N`: A, C1, C7, C15, D1, D2, D4.
