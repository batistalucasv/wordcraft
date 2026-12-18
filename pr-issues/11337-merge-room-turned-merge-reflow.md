# merge_room stops before a turned merge that placement accepts after reflow, misaligning an earlier Bottom merge

Impact: P2 — bottom/center-aligned text of an earlier vertical merge is aligned into only the first row of its fragment although the next row is in fact placed in the same band, so the text sits visibly too high in the merged cell (wrong layout a user would keep/print). Confirmed by source tracing on current main; not run (static review).

Origin: PR #11337 (head `d431d7c9462945f3c219d91c3feea8d316f6028a`, merged), which added the `defer_merge` look-ahead in `merge_room`. Open review thread: https://github.com/storytold/wordcraft/pull/11337#discussion_r4971770034 — verified still present on current main (`f89693b61cfa298cfd37b6b3969f83af85d6e46e`); no existing issue found (searched `11328 merge_room`, `turned text merge align drawing`, `11337`).

Reproduction scenario:
1. Four exact-height 30pt rows beside a drawing, leaving a 70pt obstructed band.
2. Row 0 has a Bottom-aligned vertical merge through row 1.
3. Row 1 has a turned-text (down-text) vertical merge through row 3 whose text runs ~80pt along the original 90pt merge length (zero insets).
4. Expected: row 1 stays in the band (its turned text reflows to the 30pt fragment), so row 0's merge fragment is 60pt and its Bottom text aligns at the bottom of those 60pt.
5. Actual: row 0's text aligns within only the first 30pt, 30pt too high, while its merged area still spans both rows.

Cause: `crates/layout/src/table_flow.rs:564` (current main) measures the candidate row's original, un-reflowed extent: `used + merged_content_bottom(r, true) > room + 0.01` → 30 + ~80 > 70, so `merge_room` returns 30 for row 0. But placement of row 1 first aligns/reflows it: `merge_room` for row 1 returns 30, `align_row_in` re-lays the turned text at `new_len = room - insets` (`crates/layout/src/table.rs:849,899`), and the placement check at `crates/layout/src/table_flow.rs:603` measures that adjusted row, whose bottom now fits the remaining 40pt, so row 1 is placed in the band. The look-ahead and placement disagree only for turned merges, whose content extent shrinks on reflow (horizontal merges only shift by `dy`, which the unaligned measure already accounts for).

Suggested fix: make the `merge_room` look-ahead use the fragment-adjusted content extent for turned merges (the extent after `align_row_in` at the room that row would get), while retaining the existing deferral for horizontal merge content that genuinely overflows the band.

Test that would prove it: the scenario above as a layout test asserting row 0's Bottom text bottom (page coordinates, e.g. via `vertical_span()`) is at the bottom of the 60pt fragment, and that row 1 is placed above the drawing; it should fail before the fix (text 30pt high) and pass after, alongside the existing #11328 test still passing.
