# Deleting the head box of a linked chain loses the whole chain's text

Follow-up to #11215 (merged, head `23f59cb31dee1ae9fe6eaa4d130220264bf11fdb`), which
repairs chains when a follower or middle box is deleted. The head box is the
remaining sibling case.

## Impact

P2 (Plausible: Word's exact behaviour here is unverified, but the result is
internally inconsistent — deleting a middle box keeps the chain's text flowing,
deleting the head destroys all of it). The chain's text lives in the head box's
story (Create Link requires the target to be empty and only sets `body.next`,
`crates/engine/src/cmd/objects/shape.rs:92-107`). Deleting the head's shape
ordinarily prunes that story, so every word that was flowing through the chain
disappears, leaving the surviving follower(s) empty. Undo aside, there is no way
back, and nothing warns that the text belonged to the chain rather than the box.

## Reproduction

1. Text box A with several paragraphs, linked to empty box B (Create Link); the
   overflow shows in B.
2. Select A's shape and press Delete (or select a range covering A's anchor and
   delete / type over it).
3. B remains, empty; all of the chain's text is gone. Compare deleting B instead
   (fixed by #11215): the text stays in A and A can link again.

## Cause (main `f89693b61cfa298cfd37b6b3969f83af85d6e46e`)

`repair_deleted_text_boxes` (`crates/engine/src/cmd.rs:171-191`) only rewrites the
`next` of surviving shown boxes whose follower was removed. When the removed box is
the head, no surviving box points at it, so nothing transfers its story (or its
`next`) to the first surviving follower. `Document::prune_text_boxes`
(`crates/doc/src/document.rs:577-640`) then drops the head's part because no shown
box and no link reaches it, text included. A repo search found no handling or test
for deleting a chain head (`deleting.*head`, `first.*linked` in engine/doc tests).

Note: dedupe search for this exact case was cut short by a GitHub search rate limit
(403) during the post-merge review; please re-check for an existing issue before
filing.

## Suggested fix

In the same before/after repair, when a removed shown box held the chain's text and
its `next` survives shown, move the story (blocks and `next`) into that follower —
or, if Word actually deletes the text with the head box, confirm that against Word
and close this as parity. Tracked deletions and Cut keep current behaviour.

## Test that would prove it

Engine test next to `deleting_middle_text_box_splices_chain`
(`crates/engine/src/cmd/objects/tests.rs`): link A → B with text in A, delete A's
shape with `text.delete`, assert the text is still in the document (in B's story)
and undo restores `[[A, B]]`. It should fail on current main (text gone).
