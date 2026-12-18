# Pasting or inserting over a linked text box follower still leaves a dangling link

Follow-up to #11215 (merged, head `23f59cb31dee1ae9fe6eaa4d130220264bf11fdb`), which
fixed #11214 for ordinary Delete/Backspace/word-delete, typing over a selection,
column-block Delete and table cell clearing/Backspace. Related already-filed gaps:
#11350 (Table Layout Delete Rows/Columns/Table), #11354 (column `text.insert` /
`text.deleteSentenceBack`), #11353 (Restrict Editing). This one is the remaining
ordinary-replacement family.

## Impact

P2 (Confirmed by source trace). Replacing a selection that contains a linked
follower's anchor by pasting a fragment, or by an insert command that first deletes
the selection, leaves the predecessor linked to the follower's now-unshown story:
Create Link stays disabled on the predecessor ("this text box is already linked:
break the link first") and the chain still reports the removed box — exactly the
#11214 symptom, reached through Paste/Insert instead of Delete.

## Reproduction

1. Two text boxes A → B linked with Create Link, text in A.
2. Select B's anchor (or a text range covering it), copy some formatted text from
   elsewhere, and Paste over the selection. Or, with B's anchor selected, Insert ›
   Table (or another insert that replaces the selection).
3. B's shape is gone, but `A.body.next` still points at B's story, the story is kept
   alive by the link during pruning, and Create Link on A is refused.

Typing over the same selection works correctly after #11215, which makes the
Paste/Insert result surprising.

## Cause (main `f89693b61cfa298cfd37b6b3969f83af85d6e46e`)

Chain repair is wired into specific callers, not into selection deletion itself.
The repairing wrapper is `delete_text_selection_effect`
(`crates/engine/src/cmd/text/delete.rs:10-25`), used by the text-delete commands and
by `insert_text` (`crates/engine/src/cmd.rs:478`). But other ordinary replacement
paths call the plain `delete_selection` with no before/after shown-set repair, e.g.:

- Fragment paste: `insert_fragment` at `crates/engine/src/cmd/paste.rs:746`
  (`let mut at = delete_selection(s)?;`). Plain-text paste goes through
  `insert_text` and is repaired; a formatted fragment is not.
- Insert commands replacing the selection: `crates/engine/src/cmd/insert/objects.rs:8`
  (`insert_block_at_caret`), `:79` (Insert Table), `:221`, `:334`, and
  `crates/engine/src/cmd/insert/items.rs:82,169,435`.

`repair_deleted_text_boxes` (`crates/engine/src/cmd.rs:171`) is only invoked from
`delete.rs`, `column.rs` (delete arm) and `table/clear.rs`; a repo search for
`repair_deleted_text_boxes` shows no other callers. Cut must keep its current
behaviour (link marks let a pasted-back box relink, #10051), so the fix cannot simply
move repair into `delete_selection_effect` unconditionally.

Note: dedupe search for this exact path was cut short by a GitHub search rate limit
(403) during the post-merge review; please re-check for an existing issue before
filing.

## Suggested fix

Give `delete_selection_effect` an explicit "ordinary replacement, repair chains"
variant (or route the paste/insert callers through
`anchored_text_boxes_before_delete` + `repair_deleted_text_boxes` like
`table/clear.rs` does), keeping Cut/Spike and tracked edits on the current path.

## Test that would prove it

Engine test next to `word_delete_and_typing_over_follower_reconnect_chain`
(`crates/engine/src/cmd/objects/tests.rs`): link A → B, select B's anchor, paste a
formatted fragment over it (and a second case: Insert Table over it); assert B's part
is pruned, `A.body.next` is `None`, and Create Link on A succeeds. Both should fail
on current main.
