# Tight/Through slot pitch uses the last line's height, so a tall line makes text overshoot below the object

Follow-up to #11321 (merged, head `9943e80a6a46cebb8873a0f487ba0f4d998f0776`), fixing
#6354: below a Tight/Through object, text steps down line slots one pitch at a time.

## Impact

P2 (Plausible: not measured in Word, but the pitch source is internally
inconsistent). If the paragraph's last line above the object is taller than the
paragraph's normal line height — a large-font run or an inline picture under
At-least or Multiple spacing — the slot pitch becomes that tall height, and the
first line below the object starts up to a tall-line-height lower than the slot
grid the surrounding lines use. That can move page breaks. Symmetrically, a
short last line (small font) makes the pitch too small, so the line lands off
the slot grid (still clear of the object, because each step re-checks the row).

## Reproduction

1. A paragraph with At-least (or Multiple) spacing, normal lines ~12pt, whose
   last line above a column-wide Tight object contains a 36pt run or inline
   picture, making that line ~40pt tall.
2. The object's bottom falls ~20pt below the current row top.
3. Expected (slot grid of the normal lines): text resumes ~24pt down (first
   12pt slot at or below the bottom). Actual: one 40pt step, text resumes
   ~40pt down, leaving a visibly larger gap than below the same object when
   the line above it is normal height.

## Cause (main `f89693b61cfa298cfd37b6b3969f83af85d6e46e`)

`Breaker::line_pitch` (`crates/layout/src/para/lines.rs:477-488`) returns the
last laid-out line's height whenever there is one:

```rust
if let Some(l) = self.lines.last().filter(|l| l.height > 0.0) {
    return l.height;
}
```

Line height is content-driven under At-least/Multiple spacing: `measure`
(`crates/layout/src/para/lines.rs:665`, height match at the end) grows the line
for tall runs/pictures. Only on the first line does `line_pitch` fall back to
the spacing-derived pitch (`Exactly` value, `max(est_h, minimum)`, grid snap).
So the same paragraph steps by different pitches depending on whether any line
precedes the object and what that line contained. `tight_slot`
(`crates/layout/src/para/lines.rs:496-510`) then steps/snaps by that pitch.

## Suggested fix

Derive the pitch from the paragraph's spacing and typical line height (the
first-line branch) regardless of the last line's content, or cap the last
line's contribution at the spacing-derived pitch. Verify against Word with a
tall line above a tight object if possible.

## Test that would prove it

Layout test next to `tight_text_below_an_object_starts_on_a_line_slot`
(`crates/layout/src/tests.rs`): same column-wide Tight rectangle, but the line
above it carries a large-font run; assert the first line below starts on the
normal-pitch slot (within 0.5pt), as in the uniform-height cases. It should
fail on current main by roughly the tall line's extra height.
