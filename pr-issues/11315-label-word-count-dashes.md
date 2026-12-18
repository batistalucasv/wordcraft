# Word count: numbered-list labels still don't split at em/en dashes

Follow-up to #11315 (merged, head `dcb486c1bf05b6af3359c6596d0b123cf26fa62a`), part of #7223.

## Impact

P2 (Plausible: Word's exact label counting is unverified, but the count is internally
inconsistent). The same text counts differently in a paragraph and in a generated
numbered-list label, so the status bar / Word Count dialog / NUMWORDS total is short by
one word per list item whose label contains an em or en dash joining two words.

## Reproduction

1. A numbered list whose level text contains a dash with no spaces, e.g. a chapter
   numbering format `Chapter %1—Opening` or `%1—%2` style literal text.
2. Each generated label (e.g. `Chapter 1—Opening`) contributes 3 words to the document
   total instead of 4; the identical text typed in a paragraph contributes 4 after #11315.

## Cause (main `f89693b61cfa298cfd37b6b3969f83af85d6e46e`)

`count_words` splits at U+2014/U+2013 (`crates/doc/src/text_walk.rs:11-19`), but the
separate label counter does not:

```rust
// crates/doc/src/text_walk.rs:23-25
fn count_label_words(s: &str) -> usize {
    s.split(char::is_whitespace).filter(|w| w.chars().any(char::is_alphanumeric)).count()
}
```

It is the counter used for generated labels in `story_word_count_of`
(`crates/doc/src/text_walk.rs:194`), which feeds `Document::word_count`, the dialog and
NUMWORDS. The label text comes from the numbering definition's literal level text
(`render_label` over `def.text`, `crates/doc/src/numbering.rs:483,587`), so dashes in
the format reach it. The CJK special case in the comment above `count_label_words`
(a CJK label stays one word) is why it isn't just `count_words`, but nothing there
justifies treating dashes differently from paragraph text.

## Suggested fix

Split label tokens at em/en dashes as well as whitespace in `count_label_words`
(keeping the CJK-label behaviour), e.g. split on
`char::is_whitespace` or `'\u{2014}' | '\u{2013}'`.

## Test that would prove it

A `wordcraft-doc` test: a document (or `story_word_count_of` fixture) with a numbering
level text like `Chapter %1—Opening` and one numbered paragraph; assert the label
contributes the same word count as the identical paragraph text. It should fail on
current main (one short) and pass after the fix.
