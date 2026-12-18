# The #11328 regression test mixes paragraph-local and page coordinates, so it cannot catch the misalignment it guards

Impact: P2 (test-only) — the regression test added by PR #11337 passes even if the earlier merge's text is aligned into the wrong fragment height, so the #11328 misalignment can regress undetected. Confirmed by source tracing on current main; not run (static review).

Origin: PR #11337 (head `d431d7c9462945f3c219d91c3feea8d316f6028a`, merged). Open review thread: https://github.com/storytold/wordcraft/pull/11337#discussion_r4971770041 — verified still present on current main (`f89693b61cfa298cfd37b6b3969f83af85d6e46e`); no existing issue found (searched `11328 merge_room`, `11337`).

Reproduction scenario: revert the `defer_merge` look-ahead in `merge_room` (the #11337 fix) and run `an_earlier_merge_stops_at_a_fitting_row_whose_merge_overflows_a_drawing_band`. Row 1 still moves past the drawing at placement and `close_merges` still truncates row 0's cell rect to ~30pt, so the fragment-height assertion passes; `EARLIER` is aligned into the full 60pt merge and overflows the closed 30pt fragment, but the text assertion also passes (see cause), so the test does not detect the regression it was written for.

Cause: `crates/layout/src/tests.rs:4711` (current main) computes `let bottom = para.lines[*l1 - 1].top + para.lines[*l1 - 1].height;` — paragraph-local coordinates — and compares it with `restart_rect.bottom()` in page coordinates at `crates/layout/src/tests.rs:4713`. Moving the text down on the page leaves this `bottom` unchanged, and the `*top >= restart_rect.y` half accepts any downward movement. The correct page-space bottom is the item's `vertical_span().1` (`crates/layout/src/placed.rs:168`), i.e. `y + last.top + last.height - first.top`.

Suggested fix: select the whole `Placed::Lines` item and assert on its `vertical_span()` against `restart_rect.y`/`restart_rect.bottom()`.

Test that would prove it: with the assertion fixed, temporarily reverting the `merge_room` `defer_merge` check makes the test fail for both Center and Bottom; with the fix in place it passes.
