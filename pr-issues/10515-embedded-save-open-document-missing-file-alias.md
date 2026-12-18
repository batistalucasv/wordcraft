# Saving an embedded file can land on an open document's path when that file is currently missing

Impact: P2 — the embedded file is written to the path an open document will save to, despite the guard whose whole point is that this never happens "by any name". The next save of that document (or AutoSave) then overwrites the embedded copy just saved; if the document is closed without saving instead, its path now holds the embedded bytes (e.g. a workbook named `Report.docx`), so reopening it fails or shows the wrong file. Confirmed by source tracing on current main; not run (static review).

Origin: PR #10515 (merged, head `e4bd075c3d2f743ae18200ac23a00fee54dbc33a`), part of #8823. Verified still present on current main (`f89693b61cfa298cfd37b6b3969f83af85d6e46e`): `crates/engine/src/cmd/objects/embedded.rs` is unchanged since the PR, and `is_an_open_file` in `crates/engine/src/io.rs:1143-1166` is as merged. No existing issue or open thread covers the missing-file case (searched `saveEmbedded`, `embedded file open document overwrite`; the PR's threads cover aliases of a file that exists).

## Reproduction

1. Open `Report.docx` (it contains an embedded workbook) and select the embedded object.
2. Delete or move `Report.docx` outside WordCraft while it stays open (or the volume holding it is temporarily unavailable), so the document's path names no file.
3. Save the embedded file to another spelling of that same path, e.g. via an agent/script: `object.saveEmbedded` with `path` = `<folder>/sub/../Report.docx`; or on a case-insensitive filesystem (default Windows/macOS) pick/type `report.docx` in the same folder in Save Embedded File As.
4. The save succeeds and writes the workbook bytes at the open document's path. The exact spelling `<folder>/Report.docx` is refused, which makes the alias success easy to miss.

## Cause

`is_an_open_file` (`crates/engine/src/io.rs:1143`) only refuses two cases: an exact `Path` equality with an open path (line 1147, which ignores `.` but not `sub/..` or letter case), and a filesystem-identity match (lines 1149-1164). When the destination does not exist, `file_identity` returns `NotFound` and the function returns `Ok(false)` immediately (lines 1151-1152) without ever comparing the destination against the open paths as paths. The comment "A path where no file exists yet replaces nothing" (line 1126) overlooks that the destination can be the (currently missing) file of a document that is still open and will write there later. The existing tests (`an_embedded_file_is_never_saved_over_an_open_document`, `an_agent_never_saves_an_embedded_file_over_an_open_document_it_cannot_read`) always keep the open document's file on disk, so every alias reaches the identity comparison.

## Suggested fix

In `is_an_open_file`, when the destination (or an open path) does not exist, also compare resolved paths: make both absolute, follow links in the nearest existing ancestor folder, and compare the remainder (the automation-root code in `crates/engine/src/file_access.rs` already resolves paths this way), with case folding where the filesystem folds case. Refuse on a match, and fail closed when resolution itself fails. Keep the identity comparison for files that exist (hard links).

## Test that would prove it

Extend `an_embedded_file_is_never_saved_over_an_open_document`: after the existing alias checks, delete the open document's file and assert that `sub/../Other.docx` (and, where the disk ignores case, the differently-cased name) is still refused with "open document" and that no file is created at the open path; a genuinely different new name still saves. This fails on current main (the alias save succeeds and creates the file) and passes with the fix.
