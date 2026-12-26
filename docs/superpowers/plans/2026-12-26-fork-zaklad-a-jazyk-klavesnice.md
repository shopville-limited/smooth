# Fork base and keyboard language: implementation plan

> **For agentic workers:** use superpowers:executing-plans. Steps use checkboxes.

**Goal:** Our own build of Smooth 0.6 that updates only from the fork and shows and changes the keyboard language.

**Architecture:** Upstream `f8599a8` plus a merge of upstream PR #558 (which contains #265). Our changes stay small, so upstream is easy to merge later.

**Tech stack:** Rust stable (MSVC), Visual Studio C++ Build Tools, `windows` crate.

**Spec:** `docs/superpowers/specs/2026-12-26-fork-zaklad-a-jazyk-klavesnice-design.md`

## Global constraints

- `REPO` = `shopville-limited/smooth`; version `0.6.101`; the program is still called `Smooth`.
- No release, no tag and no pull request upstream.
- Nothing polls. Texts go through `tr("…")`, with a line in every file of `crates/core/src/lang`.
- Try with `--try` before the installed copy is replaced. The user's `config.toml` keeps `clipboard = false`.

## Review focus

- Win+Space must not open Start afterwards: `the_layout_of_the_keyboard` (task 2).
- Alt+Shift+Tab, Ctrl+Alt+Shift and AltGr must not change the language: `alt_and_shift_alone_change_the_language` (task 2).
- One keyboard only: no indicator, and Windows keeps the keys: same test with `layout: false`, and a bar test (task 2).
- A release of the original project is never offered: test in `release.rs` (task 1).
- A key released behind the lock screen must not leave Alt or Win "held": existing `agree` tests stay green (task 2).

### Task 1: The fork's own identity

**Files:** `crates/core/src/release.rs`, `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`

- [ ] Baseline: `cargo test --workspace` on the untouched code; note failures that were there before.
- [ ] In the tests of `release.rs`, make the sample use `shopville-limited/smooth`, and assert that an answer whose three addresses are of `fursonek/smooth` reads as `None`. Run: fails.
- [ ] Set `REPO`. Run `cargo test -p smooth-core`: passes.
- [ ] Version `0.6.101`, `cargo check`, a `## 0.6.101` section in the changelog. Commit.

### Task 2: Keyboard language

**Files:** the 16 files of #558; `crates/core/src/lang/*.txt`

**Produces:** `layouts::{list, of, choose, after, alt_shift}`, `Key::{Layout(bool), LayoutDone, LayoutNext, Released}`, `Menu::Keyboard`, `Pill::Layout`, `bar.language`.

- [ ] `git merge pr558`. Keep both sides in `keys.rs` enums, statics, `Machine`, `On` and tests.
- [ ] `agree` keeps the signature with `now` and the handling of Win from ours, and takes the Alt/Shift rules from #558.
- [ ] The Win+Space verdict keeps `mask: down && !was` from ours; the test of #558 expects `mask: true` there.
- [ ] `app.rs`: keep `instead_of_bubble` and `take_keys`; `layout_keys` is called from `take_keys`, and the keyboard hook also runs when only the language keys need it.
- [ ] `bar.rs`: keep `Pill::Next(start, title)` and add `Pill::Layout`. `menu.rs`: keep both menus.
- [ ] Add a bar test: the status island is wider with two keyboards than with one, and not when `bar.language` is off.
- [ ] Add `Keyboard language` to every language file (Czech: `Jazyk klávesnice`).
- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`. Commit the merge.

### Task 3: Try, install, publish the branch

- [ ] `--render bar` dark and light in Czech; look at the pictures.
- [ ] Build `--release`. Run with `--try`; check that it lives and leaves no `crash.txt`.
- [ ] Back up `config.toml`, then `--install`. Check version, processes, `clipboard = false`; add `show_desktop` to `bar.order`, set the language to Czech.
- [ ] `taskkill /F` on the main process: the taskbar comes back, and `--watch` starts Smooth again if it ran over a minute.
- [ ] Review the whole branch, then push it to the fork.
