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
| A3 | Open the About dialog. | The version, the BSD-2-Clause license and the app name show. |
| A4 | Close the app. Run it from the terminal and look at the output. | No `CRITICAL` or `WARNING` lines. |

### B. Main window (P3)

| ID | Step | Expected result |
| --- | --- | --- |
| B1 | Look at the layout preview. | It shows 3 displays in the same order and at the same positions as GNOME Settings > Displays. |
| B2 | Click a display in the preview. | It becomes the display to align (target). |
| B3 | Select the reference display in the drop-down. Then select the same display as target and as reference. | The preview shows the reference in blue. If both drop-downs show the same display, the banner says to select two different displays and "Start Alignment" is disabled. Clicking the reference display in the preview swaps the two instead. |
| B4 | Disconnect one external display while the window is open. | The preview updates. Nothing crashes. |
| B5 | Connect it again. | The preview updates. The connector name can change (for example DP-7 to DP-8). The app still works. |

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

A click or Enter on the target overlay closes the overlays and applies the change (group D). Arrow keys also work when the pointer is on the reference display, and the mouse wheel moves the line by 1 px (10 px with Shift).

Debug builds (`Devel` profile) accept `DA_START_ALIGNMENT=<target>,<reference>` (connector names, for example `Meta-1,Meta-2`). The overlays then open right after the first state load, without a click on "Start Alignment". The headless checks use it. Never use it on a live session without being ready to press Esc.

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

### E. Special cases (P5, P6)

| ID | Step | Expected result |
| --- | --- | --- |
| E1 | Turn on fractional scaling: `gsettings set org.gnome.mutter experimental-features "['scale-monitor-framebuffer']"`, log out and in, set eDP-1 to 125 %. Then do D1 with eDP-1 as target. | The guide lines are sharp. The result is correct at the aligned height. |
| E2 | Undo E1: set 100 %, then `gsettings reset org.gnome.mutter experimental-features`. | The session is as before. |
| E3 | Mirror 2 displays in GNOME Settings, then start the app. | The mirrored pair shows as one display. Alignment works or the app shows a clear message. |
| E4 | Disconnect the target display while the overlays show. | The overlays close. The app shows a message. The layout does not change. |
| E5 | Start the app with only the laptop display. | The app shows that it needs 2 or more displays. |
| E6 | Align a display that is above or below the reference (top or bottom edge box). | The result is correct, like D1. |

## Report

Copy this table into the PR or the issue. Use Pass, Fail or Skip.

| ID | Result | Notes |
| --- | --- | --- |
| A1 | | |

For each Fail, write what you saw and add `/tmp/before.txt` and `/tmp/after.txt`.

## When to run

- After a phase is merged: the tests of that phase.
- Before each stable tag `vX.Y.Z`: all tests that are not "not yet".
- Before an rc tag `vX.Y.Z-rc.N`: A, C1, C7, D1, D2, D4.
