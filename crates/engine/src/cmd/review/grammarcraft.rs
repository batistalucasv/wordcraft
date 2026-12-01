use serde_json::{Value, json};
use wordcraft_doc::{Paragraph, Path, Pos, StoryRef};
use wordcraft_proof::{IssueKind, ProofLang};

use super::{CmdError, CmdResult, Selection, Session, p, parse_pos, pos_json, sel_result};

const MAX_CLI_INPUT_BYTES: usize = 4 * 1024 * 1024;
#[cfg(not(target_arch = "wasm32"))]
const MAX_CLI_OUTPUT_BYTES: u64 = 8 * 1024 * 1024;
#[cfg(not(target_arch = "wasm32"))]
const CLI_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
const MAX_OVERVIEW_ISSUES: usize = 500;
const READING_WPM: f64 = 200.0;

/// GrammarCraft writing goals and real-time assistant settings stored on [`Session`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WritingPrefs {
    pub audience: String,
    pub formality: String,
    pub preset: String,
    pub realtime: bool,
}

impl Default for WritingPrefs {
    fn default() -> Self {
        Self { audience: "general".into(), formality: "neutral".into(), preset: "default".into(), realtime: true }
    }
}

impl WritingPrefs {
    pub fn to_json(&self) -> Value {
        json!({
            "audience": self.audience,
            "formality": self.formality,
            "preset": self.preset,
            "realtime": self.realtime,
        })
    }

    fn effective_goals(&self) -> (&str, &str) {
        if self.audience == "general" && self.formality == "neutral" {
            return match self.preset.as_str() {
                "academic" => ("specialized", "formal"),
                "technical" => ("technical_executive", "neutral"),
                "marketing" => ("general", "informal"),
                _ => (self.audience.as_str(), self.formality.as_str()),
            };
        }
        (self.audience.as_str(), self.formality.as_str())
    }
}

fn preset_defaults(preset: &str) -> (&'static str, &'static str) {
    match preset {
        "academic" => ("specialized", "formal"),
        "technical" => ("technical_executive", "neutral"),
        "marketing" => ("general", "informal"),
        _ => ("general", "neutral"),
    }
}

fn validate_opt_enum(v: &Value, key: &str, allowed: &[&str]) -> Result<Option<String>, CmdError> {
    let Some(raw) = v.get(key) else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    let Some(val) = raw.as_str() else {
        return Err(CmdError::Params(format!("`{key}` must be a string")));
    };
    if !allowed.contains(&val) {
        return Err(CmdError::Params(format!("invalid `{key}` {val:?}")));
    }
    Ok(Some(val.to_string()))
}

fn validate_opt_bool(v: &Value, key: &str) -> Result<Option<bool>, CmdError> {
    let Some(raw) = v.get(key) else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    raw.as_bool().map(Some).ok_or_else(|| CmdError::Params(format!("`{key}` must be a boolean")))
}

struct ParaSlice {
    path: Path,
    doc_start: usize,
    doc_end: usize,
}

struct CollectedBody {
    text: String,
    slices: Vec<ParaSlice>,
    lang_tag: String,
    words: usize,
    flesch_ease: f64,
    reading_minutes: f64,
}

#[derive(Default)]
struct IssueCounts {
    total: usize,
    spelling: usize,
    grammar: usize,
    clarity: usize,
    style: usize,
}

impl IssueCounts {
    fn record(&mut self, category: &str) {
        self.total = self.total.saturating_add(1);
        match category {
            "spelling" => self.spelling = self.spelling.saturating_add(1),
            "grammar" => self.grammar = self.grammar.saturating_add(1),
            "clarity" => self.clarity = self.clarity.saturating_add(1),
            _ => self.style = self.style.saturating_add(1),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "total": self.total,
            "spelling": self.spelling,
            "grammar": self.grammar,
            "clarity": self.clarity,
            "style": self.style,
        })
    }
}

pub(super) fn writing_prefs(s: &mut Session, v: &Value) -> CmdResult {
    let audience = validate_opt_enum(v, "audience", &["general", "specialized", "technical_executive"])?;
    let formality = validate_opt_enum(v, "formality", &["informal", "neutral", "formal"])?;
    let preset = validate_opt_enum(v, "preset", &["default", "academic", "technical", "marketing", "concise"])?;
    let realtime = validate_opt_bool(v, "realtime")?;

    if let Some(p_name) = preset {
        let (def_aud, def_form) = preset_defaults(&p_name);
        s.writing_prefs.preset = p_name;
        if audience.is_none() {
            s.writing_prefs.audience = def_aud.to_string();
        }
        if formality.is_none() {
            s.writing_prefs.formality = def_form.to_string();
        }
    }
    if let Some(a) = audience {
        s.writing_prefs.audience = a;
    }
    if let Some(f) = formality {
        s.writing_prefs.formality = f;
    }
    if let Some(rt) = realtime {
        s.writing_prefs.realtime = rt;
    }
    Ok(s.writing_prefs.to_json())
}

pub(super) fn editor_overview(s: &mut Session, _v: &Value) -> CmdResult {
    Ok(compute_overview(s))
}

fn compute_overview(s: &Session) -> Value {
    let body = collect_body(s);
    let (audience, formality) = s.writing_prefs.effective_goals();
    if !body.text.trim().is_empty()
        && let Some(cli_json) = run_grammarcraft_cli(&body.text, &body.lang_tag, audience, formality)
        && let Some(overview) = build_cli_overview(s, &body, &cli_json)
    {
        return overview;
    }
    build_builtin_overview(s, &body)
}

pub(super) fn apply_editor_fix(s: &mut Session, v: &Value) -> CmdResult {
    let start = v.get("start").and_then(parse_pos).ok_or_else(|| CmdError::Params("`start` (Pos) is required".into()))?;
    let end = v.get("end").and_then(parse_pos).ok_or_else(|| CmdError::Params("`end` (Pos) is required".into()))?;
    let replacement = p::req_str(v, "replacement")?.to_string();

    validate_pos_range(s, &start, &end)?;
    s.sel = Selection { anchor: start, focus: end };
    crate::cmd::type_text(s, &replacement)?;
    sel_result(s)
}

pub(super) fn apply_all_editor_fixes(s: &mut Session, v: &Value) -> CmdResult {
    let category = validate_opt_enum(v, "category", &["all", "spelling", "grammar", "clarity", "style"])?.unwrap_or_else(|| "all".into());
    let overview = compute_overview(s);
    let fixes = collect_non_overlapping_fixes(s, &overview, &category);

    let mut applied = 0usize;
    for (start, end, replacement) in fixes.into_iter().rev() {
        if validate_pos_range(s, &start, &end).is_ok() {
            s.sel = Selection { anchor: start, focus: end };
            crate::cmd::type_text(s, &replacement)?;
            applied = applied.saturating_add(1);
        }
    }

    let fresh = compute_overview(s);
    Ok(json!({ "applied": applied, "overview": fresh }))
}

fn collect_non_overlapping_fixes(s: &Session, overview: &Value, category: &str) -> Vec<(Pos, Pos, String)> {
    let Some(items) = overview.get("issues").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut candidates: Vec<(Pos, Pos, String)> = Vec::new();
    for item in items {
        if let Some(fix) = extract_applicable_fix(s, item, category) {
            candidates.push(fix);
        }
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    let mut accepted: Vec<(Pos, Pos, String)> = Vec::with_capacity(candidates.len());
    let mut last_end: Option<Pos> = None;
    for (start, end, rep) in candidates {
        let overlaps = last_end.as_ref().is_some_and(|prev| start < *prev || (start == end && start == *prev));
        if overlaps {
            continue;
        }
        last_end = Some(end.clone());
        accepted.push((start, end, rep));
    }
    accepted
}

fn extract_applicable_fix(s: &Session, item: &Value, category: &str) -> Option<(Pos, Pos, String)> {
    let item_cat = item.get("category").and_then(Value::as_str)?;
    if category != "all" && item_cat != category {
        return None;
    }
    let replacement = item.get("suggestions").and_then(Value::as_array)?.first()?.as_str()?.to_string();
    let start = item.get("start").and_then(parse_pos)?;
    let end = item.get("end").and_then(parse_pos)?;
    if start == end && replacement.is_empty() {
        return None;
    }
    validate_pos_range(s, &start, &end).ok()?;
    Some((start, end, replacement))
}

fn validate_pos_range(s: &Session, start: &Pos, end: &Pos) -> Result<(), CmdError> {
    if start.story != end.story {
        return Err(CmdError::Params("`start` and `end` must be in the same story".into()));
    }
    let Some(p_start) = s.doc.para_at(start) else {
        return Err(CmdError::Params("invalid `start` position".into()));
    };
    if start.off > p_start.len() || !p_start.text.is_char_boundary(start.off) {
        return Err(CmdError::Params("invalid `start` offset".into()));
    }
    let Some(p_end) = s.doc.para_at(end) else {
        return Err(CmdError::Params("invalid `end` position".into()));
    };
    if end.off > p_end.len() || !p_end.text.is_char_boundary(end.off) {
        return Err(CmdError::Params("invalid `end` offset".into()));
    }
    if start > end {
        return Err(CmdError::Params("`start` must not be after `end`".into()));
    }
    Ok(())
}

fn collect_body(s: &Session) -> CollectedBody {
    let paths = s.doc.para_paths(StoryRef::Body);
    let mut text = String::new();
    let mut slices = Vec::with_capacity(paths.len());
    let mut non_skip_langs: Vec<(ProofLang, usize)> = Vec::new();
    let mut all_langs: Vec<(ProofLang, usize)> = Vec::new();
    let mut words = 0usize;
    let mut sentences = SentenceCounter::default();
    let mut plain_paras = Vec::with_capacity(paths.len());

    for path in paths {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else {
            continue;
        };
        if !slices.is_empty() {
            text.push('\n');
            sentences.feed_char('\n');
        }
        let doc_start = text.len();
        text.push_str(&p.text);
        let doc_end = text.len();
        slices.push(ParaSlice { path, doc_start, doc_end });

        let runs = wordcraft_layout::para::proof_runs(&s.doc, p, None);
        for run in &runs {
            let len = run.range.len();
            if len == 0 {
                continue;
            }
            add_lang_weight(&mut all_langs, run.lang, len);
            if !run.skip {
                add_lang_weight(&mut non_skip_langs, run.lang, len);
            }
        }

        let plain = p.plain_text();
        words = words.saturating_add(wordcraft_doc::count_words(&plain));
        sentences.feed_str(&plain);
        plain_paras.push(plain);
    }

    let primary_lang = resolve_primary_lang(s, &non_skip_langs, &all_langs);
    let lang_tag = primary_lang.tag().to_string();
    let sentence_count = sentences.finish(words);
    let (flesch_ease, reading_minutes) = compute_readability(&plain_paras, words, sentence_count, primary_lang);

    CollectedBody { text, slices, lang_tag, words, flesch_ease, reading_minutes }
}

fn add_lang_weight(weights: &mut Vec<(ProofLang, usize)>, lang: ProofLang, len: usize) {
    if let Some((_, total)) = weights.iter_mut().find(|(l, _)| *l == lang) {
        *total = total.saturating_add(len);
    } else {
        weights.push((lang, len));
    }
}

fn pick_heaviest_lang(weights: &[(ProofLang, usize)]) -> Option<ProofLang> {
    weights.iter().filter(|(lang, _)| *lang != ProofLang::Other).max_by_key(|(_, w)| *w).map(|(lang, _)| *lang)
}

fn resolve_primary_lang(s: &Session, non_skip: &[(ProofLang, usize)], all: &[(ProofLang, usize)]) -> ProofLang {
    if let Some(lang) = pick_heaviest_lang(non_skip).or_else(|| pick_heaviest_lang(all)) {
        return lang;
    }
    let fallback_tag = s.doc.styles.default_chr.lang.as_deref().or(s.prefs.default_language.as_deref());
    let resolved = ProofLang::from_tag(fallback_tag);
    if resolved == ProofLang::Other { ProofLang::En } else { resolved }
}

#[derive(Default)]
struct SentenceCounter {
    sentences: usize,
    saw_word_char: bool,
    pending_punct: bool,
}

impl SentenceCounter {
    fn feed_str(&mut self, s: &str) {
        for ch in s.chars() {
            self.feed_char(ch);
        }
    }

    fn feed_char(&mut self, ch: char) {
        if self.pending_punct {
            self.pending_punct = false;
            if is_sentence_follower(ch) {
                self.sentences = self.sentences.saturating_add(1);
                self.saw_word_char = false;
            }
        }
        if ch.is_alphanumeric() {
            self.saw_word_char = true;
        } else if is_terminal_punct(ch) && self.saw_word_char {
            self.pending_punct = true;
        }
    }

    fn finish(mut self, words: usize) -> usize {
        if words == 0 {
            return 0;
        }
        if self.pending_punct {
            self.sentences = self.sentences.saturating_add(1);
        }
        self.sentences.max(1)
    }
}

const fn is_terminal_punct(ch: char) -> bool {
    matches!(ch, '.' | '!' | '?' | '…')
}

const fn is_sentence_follower(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '"' | '\'' | '”' | '’' | '»' | ')' | ']')
}

fn compute_readability(plain_paras: &[String], words: usize, sentences: usize, lang: ProofLang) -> (f64, f64) {
    if words == 0 || sentences == 0 {
        return (0.0, 0.0);
    }
    let limits = wordcraft_proof::hyphen::Limits::default();
    let mut syllables = 0usize;
    for para in plain_paras {
        syllables = syllables.saturating_add(count_para_syllables(para, &limits, lang));
    }
    let syllables = syllables.max(words) as f64;
    let words_f = words as f64;
    let sentences_f = sentences as f64;
    let words_per_sentence = words_f / sentences_f;
    let syllables_per_word = syllables / words_f;
    let flesch = (206.835 - 1.015 * words_per_sentence - 84.6 * syllables_per_word).clamp(0.0, 100.0);
    let reading_minutes = words_f / READING_WPM;
    (if flesch.is_finite() { flesch } else { 0.0 }, if reading_minutes.is_finite() { reading_minutes } else { 0.0 })
}

fn count_para_syllables(text: &str, limits: &wordcraft_proof::hyphen::Limits, lang: ProofLang) -> usize {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
        .filter(|w| w.chars().any(char::is_alphabetic))
        .map(|word| {
            let hyphen_syllables = wordcraft_proof::hyphen::hyphen_points_in(word, limits, lang).len().saturating_add(1);
            let vowel_syllables = count_vowel_groups(word);
            hyphen_syllables.max(vowel_syllables).max(1)
        })
        .sum()
}

fn count_vowel_groups(word: &str) -> usize {
    let mut groups = 0usize;
    let mut in_vowel = false;
    for ch in word.chars() {
        let vowel = is_vowel(ch);
        if vowel && !in_vowel {
            groups = groups.saturating_add(1);
        }
        in_vowel = vowel;
    }
    groups.max(1)
}

const fn is_vowel(ch: char) -> bool {
    matches!(
        ch,
        'a' | 'e'
            | 'i'
            | 'o'
            | 'u'
            | 'y'
            | 'A'
            | 'E'
            | 'I'
            | 'O'
            | 'U'
            | 'Y'
            | 'á'
            | 'à'
            | 'â'
            | 'ã'
            | 'é'
            | 'ê'
            | 'í'
            | 'ó'
            | 'ô'
            | 'õ'
            | 'ú'
            | 'ü'
            | 'Á'
            | 'À'
            | 'Â'
            | 'Ã'
            | 'É'
            | 'Ê'
            | 'Í'
            | 'Ó'
            | 'Ô'
            | 'Õ'
            | 'Ú'
            | 'Ü'
    )
}

fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.get(..end).unwrap_or("")
}

#[cfg(target_arch = "wasm32")]
fn run_grammarcraft_cli(_text: &str, _lang_tag: &str, _audience: &str, _formality: &str) -> Option<Value> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn run_grammarcraft_cli(text: &str, lang_tag: &str, audience: &str, formality: &str) -> Option<Value> {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};

    let bin = std::env::var_os("GRAMMARCRAFT_BIN").filter(|v| !v.is_empty()).unwrap_or_else(|| std::ffi::OsString::from("grammarcraft-cli"));

    let mut child = Command::new(&bin)
        .args(["quick-review", "--stdin", "--lang", lang_tag, "--audience", audience, "--formality", formality, "--format", "json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    let payload = truncate_utf8(text, MAX_CLI_INPUT_BYTES).as_bytes().to_vec();
    let writer = child.stdin.take().map(|mut stdin| {
        std::thread::spawn(move || {
            let _ = stdin.write_all(&payload);
        })
    });
    let reader = child.stdout.take().map(|stdout| {
        std::thread::spawn(move || {
            let mut out = Vec::new();
            let _ = stdout.take(MAX_CLI_OUTPUT_BYTES).read_to_end(&mut out);
            out
        })
    });

    let deadline = std::time::Instant::now() + CLI_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };

    let status = status?;
    if let Some(handle) = writer {
        let _ = handle.join();
    }
    if !status.success() {
        return None;
    }
    let bytes = reader.and_then(|handle| handle.join().ok())?;
    serde_json::from_slice::<Value>(&bytes).ok()
}

fn build_cli_overview(s: &Session, body: &CollectedBody, cli_json: &Value) -> Option<Value> {
    let raw_issues = cli_json.get("issues").and_then(Value::as_array)?;
    let mut counts = IssueCounts::default();
    let mut issues = Vec::new();

    for item in raw_issues {
        if issues.len() >= MAX_OVERVIEW_ISSUES {
            break;
        }
        let Some(mapped) = map_cli_issue(s, body, item, &mut counts) else {
            continue;
        };
        issues.push(mapped);
    }

    let language = cli_json.get("language").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).unwrap_or(&body.lang_tag);
    let score = extract_cli_score(cli_json.get("score"));
    let tone = extract_cli_tone(cli_json.get("tone"));

    Some(json!({
        "engine": "grammarcraft-cli",
        "language": language,
        "score": score,
        "fleschEase": body.flesch_ease,
        "readingMinutes": body.reading_minutes,
        "tone": tone,
        "prefs": s.writing_prefs.to_json(),
        "counts": counts.to_json(),
        "issues": issues,
    }))
}

fn map_cli_issue(s: &Session, body: &CollectedBody, item: &Value, counts: &mut IssueCounts) -> Option<Value> {
    let start_byte = item.get("start").and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok())?;
    let end_byte = item.get("end").and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok())?;
    let start_pos = doc_offset_to_pos(s, &body.slices, start_byte)?;
    let end_pos = doc_offset_to_pos(s, &body.slices, end_byte)?;
    if start_pos > end_pos {
        return None;
    }

    let rule_id = item.get("rule_id").or_else(|| item.get("ruleId")).and_then(Value::as_str).unwrap_or("grammarcraft.rule");
    let raw_cat = item.get("category").and_then(Value::as_str).unwrap_or("");
    let category = normalize_category(raw_cat, rule_id);
    let severity = item.get("severity").and_then(Value::as_str).unwrap_or("warning");
    let title = item.get("title").and_then(Value::as_str).unwrap_or("");
    let explanation = item.get("explanation").and_then(Value::as_str).unwrap_or("");
    let text = slice_doc_text(s, &body.text, &start_pos, &end_pos, start_byte, end_byte, item);
    let suggestions = extract_cli_suggestions(item);

    counts.record(category);

    Some(json!({
        "category": category,
        "severity": severity,
        "ruleId": rule_id,
        "title": title,
        "explanation": explanation,
        "text": text,
        "suggestions": suggestions,
        "start": pos_json(&start_pos),
        "end": pos_json(&end_pos),
    }))
}

fn doc_offset_to_pos(s: &Session, slices: &[ParaSlice], byte_off: usize) -> Option<Pos> {
    let idx = slices.partition_point(|sl| sl.doc_end < byte_off);
    let sl = slices.get(idx)?;
    if byte_off < sl.doc_start || byte_off > sl.doc_end {
        return None;
    }
    let para = s.doc.para(StoryRef::Body, &sl.path)?;
    let off = para.clamp(byte_off.saturating_sub(sl.doc_start));
    Some(Pos { story: StoryRef::Body, path: sl.path.clone(), off })
}

fn slice_doc_text(s: &Session, joined: &str, start_pos: &Pos, end_pos: &Pos, start_byte: usize, end_byte: usize, item: &Value) -> String {
    if start_pos.path == end_pos.path
        && let Some(p) = s.doc.para(StoryRef::Body, &start_pos.path)
        && let Some(slice) = p.text.get(start_pos.off..end_pos.off)
    {
        return slice.to_string();
    }
    if start_byte <= end_byte
        && let Some(slice) = joined.get(start_byte..end_byte)
    {
        return slice.to_string();
    }
    item.get("excerpt").or_else(|| item.get("text")).and_then(Value::as_str).unwrap_or("").to_string()
}

fn normalize_category(raw: &str, rule_id: &str) -> &'static str {
    let lower = raw.trim().to_ascii_lowercase();
    if lower == "spelling" || (lower == "spelling_and_grammar" && rule_id == "proof.spelling") {
        "spelling"
    } else if lower == "grammar" || lower == "spelling_and_grammar" {
        "grammar"
    } else if lower == "clarity" || lower == "clarity_and_conciseness" {
        "clarity"
    } else {
        "style"
    }
}

fn extract_cli_suggestions(item: &Value) -> Vec<String> {
    if let Some(arr) = item.get("replacements").and_then(Value::as_array) {
        return arr.iter().filter_map(|r| r.get("text").and_then(Value::as_str).or_else(|| r.as_str()).map(str::to_string)).collect();
    }
    if let Some(arr) = item.get("suggestions").and_then(Value::as_array) {
        return arr.iter().filter_map(|r| r.as_str().or_else(|| r.get("text").and_then(Value::as_str)).map(str::to_string)).collect();
    }
    Vec::new()
}

fn extract_cli_score(val: Option<&Value>) -> u64 {
    let Some(val) = val else { return 100 };
    if let Some(n) = val.get("score").and_then(Value::as_u64).or_else(|| val.as_u64()) {
        return n.min(100);
    }
    if let Some(f) = val.get("score").and_then(Value::as_f64).or_else(|| val.as_f64())
        && f.is_finite()
    {
        return f.clamp(0.0, 100.0).round() as u64;
    }
    100
}

fn extract_cli_tone(val: Option<&Value>) -> String {
    let Some(val) = val else { return "neutral".into() };
    if let Some(s) = val.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return s.to_string();
    }
    if let Some(arr) = val.get("dominant").and_then(Value::as_array) {
        let kinds: Vec<&str> = arr.iter().filter_map(|t| t.get("kind").and_then(Value::as_str)).take(3).collect();
        if !kinds.is_empty() {
            return kinds.join(", ");
        }
    }
    "neutral".into()
}

fn build_builtin_overview(s: &Session, body: &CollectedBody) -> Value {
    let mut counts = IssueCounts::default();
    let mut issues = Vec::new();
    let mut penalty = 0.0_f64;
    let spelling = s.prefs.spelling();

    'outer: for slice in &body.slices {
        let Some(p) = s.doc.para(StoryRef::Body, &slice.path) else {
            continue;
        };
        let runs = wordcraft_layout::para::proof_runs(&s.doc, p, None);
        let list_item = wordcraft_layout::para::is_list_item(&s.doc, p);
        for issue in wordcraft_layout::para::paragraph_issues(p, &runs, &spelling, true, list_item) {
            let (entry, weight, category) = builtin_issue_json(p, &slice.path, issue);
            counts.record(category);
            penalty += weight;
            issues.push(entry);
            if issues.len() >= MAX_OVERVIEW_ISSUES {
                break 'outer;
            }
        }
    }

    let score = compute_builtin_score(body.words, &issues, penalty);
    let tone = detect_simple_tone(&body.text);

    json!({
        "engine": "wordcraft-proof",
        "language": body.lang_tag,
        "score": score,
        "fleschEase": body.flesch_ease,
        "readingMinutes": body.reading_minutes,
        "tone": tone,
        "prefs": s.writing_prefs.to_json(),
        "counts": counts.to_json(),
        "issues": issues,
    })
}

fn builtin_issue_json(p: &Paragraph, path: &Path, issue: wordcraft_proof::Issue) -> (Value, f64, &'static str) {
    let a = Pos { story: StoryRef::Body, path: path.clone(), off: p.clamp(issue.start) };
    let b = Pos { story: StoryRef::Body, path: path.clone(), off: p.clamp(issue.end) };
    let word = p.text.get(a.off..b.off).unwrap_or("").to_string();
    let is_spelling = issue.kind == IssueKind::Spelling;
    let (category, severity, rule_id, title, weight) =
        if is_spelling { ("spelling", "error", "proof.spelling", "Spelling", 5.0) } else { ("grammar", "warning", "proof.grammar", "Grammar", 2.5) };
    let explanation = if is_spelling && issue.message.is_empty() { "Possible spelling mistake".to_string() } else { issue.message };
    let suggestions = if is_spelling && issue.suggestions.is_empty() { wordcraft_proof::suggest_in(&word, 6, issue.lang) } else { issue.suggestions };

    let json = json!({
        "category": category,
        "severity": severity,
        "ruleId": rule_id,
        "title": title,
        "explanation": explanation,
        "text": word,
        "suggestions": suggestions,
        "start": pos_json(&a),
        "end": pos_json(&b),
    });
    (json, weight, category)
}

fn compute_builtin_score(words: usize, issues: &[Value], penalty: f64) -> u64 {
    if words == 0 || issues.is_empty() {
        return 100;
    }
    let word_scale = (words.max(20) as f64) / 20.0;
    let normalized = (penalty / word_scale) * 4.0;
    (100.0 - normalized).clamp(0.0, 100.0).round() as u64
}

fn detect_simple_tone(text: &str) -> String {
    const CUES: &[(&str, &str)] = &[
        ("therefore", "formal"),
        ("furthermore", "formal"),
        ("regarding", "formal"),
        ("portanto", "formal"),
        ("please", "cordial"),
        ("thank", "cordial"),
        ("thanks", "cordial"),
        ("obrigado", "cordial"),
        ("gracias", "cordial"),
        ("however", "analytical"),
        ("evidence", "analytical"),
        ("contudo", "analytical"),
        ("must", "assertive"),
        ("clearly", "assertive"),
        ("maybe", "hesitant"),
        ("perhaps", "hesitant"),
        ("urgent", "urgent"),
        ("immediately", "urgent"),
    ];
    let mut hits: Vec<(&str, usize)> = Vec::new();
    for raw in text.split(|c: char| !c.is_alphabetic()) {
        if raw.is_empty() {
            continue;
        }
        let lower = raw.to_ascii_lowercase();
        if let Some((_, tone)) = CUES.iter().find(|(cue, _)| *cue == lower) {
            if let Some((_, count)) = hits.iter_mut().find(|(t, _)| t == tone) {
                *count = count.saturating_add(1);
            } else {
                hits.push((tone, 1));
            }
        }
    }
    hits.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let top: Vec<&str> = hits.into_iter().take(2).map(|(t, _)| t).collect();
    if top.is_empty() { "neutral".into() } else { top.join(", ") }
}
