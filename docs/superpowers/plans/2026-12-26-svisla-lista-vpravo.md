# The bar upright on the right: implementation plan

> **For agentic workers:** use superpowers:executing-plans.

**Goal:** Variant B (upstream #335) in our version, with the keyboard language and the desktop button on every edge.

**Spec:** `docs/superpowers/specs/2026-12-26-svisla-lista-vpravo-design.md`

## Review focus

- Desktop button on a side bar: in the bottom corner, never over another island, left out when the column is full (task 1).
- Top and bottom look as before (task 1: the layout tests of 0.6.x stay as they are).
- The language in a column: shown only when there is a choice, and it fits the width (task 1).
- Full-screen game below the desktop: the bar stays (`the_desktop_can_lie_over_a_window`, and by hand in task 2).
- Changing the edge gives the old strip back (by hand in task 2).

### Task 1: Merge and complete

- [x] Merge `pr335`; keep both sides, ours for everything newer than its base.
- [x] `layout::islands`: the desktop button goes to the end of the axis on all edges. Tests for right and left.
- [x] Status island and `Pill::Layout` in a column. Test of the width.
- [x] Translations in every file; version 0.6.103; changelog.
- [x] Pictures in `fork.yml`: bar on the bottom and right, home, start, quick; Czech; dark and light.
- [x] fmt, clippy and tests pass on GitHub; look at the pictures.

### Task 2: On the computer

- [x] `--try` with separate data, then install and set `edge = "right"`.
- [x] Work area, maximised window, desktop over the game, forced end (only after a minute of running does it come back), bottom and right again.
