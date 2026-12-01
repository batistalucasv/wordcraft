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
pub const MAX_STYLE_RULES: usize = 256;
pub const MAX_STYLE_GUIDE_JSON_BYTES: usize = 512 * 1024;
const MAX_STYLE_PATTERN_BYTES: usize = 256;

/// One declarative style-guide rule evaluated during `review.editorOverview`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StyleGuideRule {
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub kind: String,
    pub pattern: String,
    #[serde(default)]
    pub replacement: String,
    #[serde(default)]
    pub message: String,
    #[serde(default, alias = "caseSensitive")]
    pub case_sensitive: bool,
}

/// Imported or active editorial style guide attached to [`WritingPrefs`].
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StyleGuideData {
    pub name: String,
    pub rules: Vec<StyleGuideRule>,
}

/// GrammarCraft writing goals and real-time assistant settings stored on [`Session`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WritingPrefs {
    pub audience: String,
    pub formality: String,
    pub preset: String,
    pub realtime: bool,
    pub live_translate: String,
    pub style_guide: Option<StyleGuideData>,
}

impl Default for WritingPrefs {
    fn default() -> Self {
        Self {
            audience: "general".into(),
            formality: "neutral".into(),
            preset: "default".into(),
            realtime: true,
            live_translate: "off".into(),
            style_guide: None,
        }
    }
}

impl WritingPrefs {
    pub fn to_json(&self) -> Value {
        json!({
            "audience": self.audience,
            "formality": self.formality,
            "preset": self.preset,
            "realtime": self.realtime,
            "liveTranslate": self.live_translate,
            "styleGuide": self.style_guide.as_ref().map(|sg| json!({
                "name": sg.name,
                "ruleCount": sg.rules.len(),
            })),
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

fn normalize_live_translate_tag(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" => Some("off"),
        "en" => Some("en"),
        "pt-br" => Some("pt-BR"),
        "es" => Some("es"),
        _ => None,
    }
}

fn validate_opt_live_translate(v: &Value, key: &str) -> Result<Option<String>, CmdError> {
    let Some(raw) = v.get(key) else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    let Some(val) = raw.as_str() else {
        return Err(CmdError::Params(format!("`{key}` must be a string")));
    };
    normalize_live_translate_tag(val)
        .map(|s| Some(s.to_string()))
        .ok_or_else(|| CmdError::Params(format!("invalid `{key}` {val:?}: expected off, en, pt-BR, or es")))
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
    let live_translate = validate_opt_live_translate(v, "liveTranslate")?;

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
    if let Some(lt) = live_translate {
        s.writing_prefs.live_translate = lt;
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
fn run_cli_json(_args: &[&str], _text: &str) -> Option<Value> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve_grammarcraft_bin() -> std::ffi::OsString {
    std::env::var_os("GRAMMARCRAFT_BIN").filter(|v| !v.is_empty()).unwrap_or_else(|| std::ffi::OsString::from("grammarcraft-cli"))
}

#[cfg(not(target_arch = "wasm32"))]
struct PersistentApiClient {
    bin: std::ffi::OsString,
    child: std::process::Child,
    stdin: std::io::BufWriter<std::process::ChildStdin>,
    stdout: std::io::BufReader<std::process::ChildStdout>,
    next_id: u64,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for PersistentApiClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl PersistentApiClient {
    fn spawn(bin: &std::ffi::OsString) -> Option<Self> {
        use std::process::{Command, Stdio};
        let mut child = Command::new(bin).args(["api", "--stdio"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let stdin = std::io::BufWriter::new(child.stdin.take()?);
        let stdout = std::io::BufReader::new(child.stdout.take()?);
        let mut client = Self { bin: bin.clone(), child, stdin, stdout, next_id: 1 };
        let health = client.call("v1.health", json!({}))?;
        (health.get("status").and_then(Value::as_str) == Some("ok")).then_some(client)
    }

    fn call(&mut self, method: &str, params: Value) -> Option<Value> {
        use std::io::{BufRead, Read, Write};
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let req = serde_json::to_string(&json!({ "api_version": "1", "id": id, "method": method, "params": params })).ok()?;
        writeln!(self.stdin, "{req}").ok()?;
        self.stdin.flush().ok()?;
        let mut line = String::new();
        let n = (&mut self.stdout).take(MAX_CLI_OUTPUT_BYTES).read_line(&mut line).ok()?;
        if n == 0 {
            return None;
        }
        let reply: Value = serde_json::from_str(line.trim_end()).ok()?;
        if reply.get("ok") != Some(&Value::Bool(true)) {
            return None;
        }
        reply.get("result").cloned()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn call_persistent_api(steps: &[(&str, Value)]) -> Option<Value> {
    static API_CLIENT: std::sync::OnceLock<std::sync::Mutex<Option<PersistentApiClient>>> = std::sync::OnceLock::new();
    let bin = resolve_grammarcraft_bin();
    let lock = API_CLIENT.get_or_init(|| std::sync::Mutex::new(None));
    let mut guard = lock.lock().ok()?;
    for attempt in 0..2 {
        let needs_spawn = guard.as_ref().is_none_or(|c| c.bin != bin);
        if needs_spawn {
            *guard = PersistentApiClient::spawn(&bin);
        }
        let client = guard.as_mut()?;
        let mut last = None;
        let mut failed = false;
        for (method, params) in steps {
            match client.call(method, params.clone()) {
                Some(res) => last = Some(res),
                None => {
                    failed = true;
                    break;
                }
            }
        }
        if !failed {
            return last;
        }
        *guard = None;
        if attempt > 0 {
            break;
        }
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn run_cli_json(args: &[&str], text: &str) -> Option<Value> {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};

    let bin = resolve_grammarcraft_bin();

    let mut child = Command::new(&bin).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;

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

fn run_grammarcraft_cli(text: &str, lang_tag: &str, audience: &str, formality: &str) -> Option<Value> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let bounded = truncate_utf8(text, MAX_CLI_INPUT_BYTES);
        if let Some(res) = call_persistent_api(&[
            ("v1.doc.set_text", json!({ "text": bounded })),
            ("v1.goals.set", json!({ "audience": audience, "formality": formality })),
            ("v1.review.check", json!({ "language": lang_tag })),
        ]) {
            return Some(res);
        }
    }
    run_cli_json(&["quick-review", "--stdin", "--lang", lang_tag, "--audience", audience, "--formality", formality, "--format", "json"], text)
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

    append_style_guide_issues(s, body, &mut issues, &mut counts);

    let language = cli_json
        .get("language")
        .or_else(|| cli_json.get("language_tag"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or(&body.lang_tag);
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
    let span = item.get("span");
    let start_byte =
        item.get("start").or_else(|| span.and_then(|sp| sp.get("start"))).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok())?;
    let end_byte = item.get("end").or_else(|| span.and_then(|sp| sp.get("end"))).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok())?;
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

    let added_style = append_style_guide_issues(s, body, &mut issues, &mut counts);
    penalty += (added_style as f64) * 1.0;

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

struct PhraseEntry {
    pt: &'static str,
    en: &'static str,
    es: &'static str,
}

const PHRASEBOOK: &[PhraseEntry] = &[
    PhraseEntry { pt: "olá, bom dia", en: "hello, good morning", es: "hola, buenos días" },
    PhraseEntry { pt: "olá, boa tarde", en: "hello, good afternoon", es: "hola, buenas tardes" },
    PhraseEntry { pt: "olá, boa noite", en: "hello, good evening", es: "hola, buenas noches" },
    PhraseEntry { pt: "bom dia", en: "good morning", es: "buenos días" },
    PhraseEntry { pt: "boa tarde", en: "good afternoon", es: "buenas tardes" },
    PhraseEntry { pt: "boa noite", en: "good evening", es: "buenas noches" },
    PhraseEntry { pt: "muito obrigado", en: "thank you very much", es: "muchas gracias" },
    PhraseEntry { pt: "muito obrigada", en: "thank you very much", es: "muchas gracias" },
    PhraseEntry { pt: "obrigado", en: "thank you", es: "gracias" },
    PhraseEntry { pt: "obrigada", en: "thank you", es: "gracias" },
    PhraseEntry { pt: "por favor", en: "please", es: "por favor" },
    PhraseEntry { pt: "bom trabalho", en: "good job", es: "buen trabajo" },
    PhraseEntry { pt: "tudo bem", en: "how are you", es: "cómo estás" },
    PhraseEntry { pt: "de nada", en: "you're welcome", es: "de nada" },
    PhraseEntry { pt: "com licença", en: "excuse me", es: "con permiso" },
    PhraseEntry { pt: "até logo", en: "see you soon", es: "hasta luego" },
    PhraseEntry { pt: "olá", en: "hello", es: "hola" },
    PhraseEntry { pt: "tchau", en: "goodbye", es: "adiós" },
];

fn resolve_translate_target(s: &Session, v: &Value, allow_off: bool) -> Result<Option<&'static str>, CmdError> {
    let tag = match validate_opt_live_translate(v, "target")? {
        Some(explicit) => explicit,
        None => s.writing_prefs.live_translate.clone(),
    };
    if tag == "off" {
        if allow_off {
            return Ok(None);
        }
        return Err(CmdError::Params("live translation target is \"off\"; pass `target` or set `liveTranslate`".into()));
    }
    Ok(normalize_live_translate_tag(&tag))
}

pub(super) fn translate_selection(s: &mut Session, v: &Value) -> CmdResult {
    let Some(target) = resolve_translate_target(s, v, false)? else {
        return Err(CmdError::Params("translation target is required".into()));
    };
    if s.sel.is_collapsed() {
        return Err(CmdError::Params("select text to translate".into()));
    }
    let selected = s.selected_text();
    let core = selected.trim();
    if core.is_empty() {
        return Err(CmdError::Params("selected text is empty".into()));
    }

    let Some((translated_core, provider)) = translate_text_with_fallback(core, target) else {
        return Ok(json!({
            "translated": false,
            "sourceText": core,
            "translatedText": core,
            "target": target,
            "provider": "none",
        }));
    };

    let lead_ws = selected.len().saturating_sub(selected.trim_start().len());
    let trail_ws = selected.len().saturating_sub(selected.trim_end().len());
    let prefix = selected.get(..lead_ws).unwrap_or("");
    let suffix = selected.get(selected.len().saturating_sub(trail_ws)..).unwrap_or("");
    let replacement = format!("{prefix}{translated_core}{suffix}");

    crate::cmd::type_text(s, &replacement)?;
    Ok(json!({
        "translated": true,
        "sourceText": core,
        "translatedText": translated_core,
        "target": target,
        "provider": provider,
    }))
}

pub(super) fn translate_live(s: &mut Session, v: &Value) -> CmdResult {
    let apply = validate_opt_bool(v, "apply")?.unwrap_or(true);
    let Some(target) = resolve_translate_target(s, v, true)? else {
        return Ok(json!({ "translated": false }));
    };
    if !s.sel.is_collapsed() {
        return Ok(json!({ "translated": false }));
    }

    let caret = s.sel.focus.clone();
    let Some((start_off, end_off, trailing_spaces, source_text)) = completed_sentence_before_caret(s, &caret) else {
        return Ok(json!({ "translated": false }));
    };

    let Some((translated_text, provider)) = translate_text_with_fallback(&source_text, target) else {
        return Ok(json!({
            "translated": false,
            "sourceText": source_text,
            "translatedText": source_text,
            "target": target,
            "provider": "none",
        }));
    };

    if translated_text == source_text {
        return Ok(json!({
            "translated": false,
            "sourceText": source_text,
            "translatedText": translated_text,
            "target": target,
            "provider": provider,
        }));
    }

    if apply {
        let start = Pos { story: caret.story, path: caret.path.clone(), off: start_off };
        let end = Pos { story: caret.story, path: caret.path.clone(), off: end_off };
        validate_pos_range(s, &start, &end)?;
        s.sel = Selection { anchor: start, focus: end };
        crate::cmd::type_text(s, &translated_text)?;
        if trailing_spaces > 0
            && let Some(p) = s.doc.para_at(&s.sel.focus)
        {
            let next_off = p.clamp(s.sel.focus.off.saturating_add(trailing_spaces));
            s.sel = Selection::caret(Pos { story: caret.story, path: caret.path, off: next_off });
        }
    }

    Ok(json!({
        "translated": true,
        "sourceText": source_text,
        "translatedText": translated_text,
        "target": target,
        "provider": provider,
    }))
}

fn completed_sentence_before_caret(s: &Session, caret: &Pos) -> Option<(usize, usize, usize, String)> {
    let p = s.doc.para_at(caret)?;
    let before = p.text.get(..caret.off)?;
    let trimmed = before.trim_end_matches(' ');
    let trailing_spaces = before.len().saturating_sub(trimmed.len());
    if trailing_spaces > 1 || !trimmed.ends_with(['.', '!', '?']) {
        return None;
    }

    let end_off = trimmed.len();
    let mut body_prefix = end_off;
    while let Some(ch) = trimmed.get(..body_prefix).and_then(|sl| sl.chars().next_back()) {
        if matches!(ch, '.' | '!' | '?') {
            body_prefix = body_prefix.saturating_sub(ch.len_utf8());
        } else {
            break;
        }
    }
    let raw_start = trimmed
        .get(..body_prefix)
        .and_then(|sl| sl.char_indices().rev().find(|&(_, ch)| matches!(ch, '\n' | '.' | '!' | '?')).map(|(i, c)| i + c.len_utf8()))
        .unwrap_or(0);
    let leading_ws = trimmed.get(raw_start..).map_or(0, |sl| sl.len().saturating_sub(sl.trim_start().len()));
    let start_off = raw_start.saturating_add(leading_ws);
    if start_off >= end_off {
        return None;
    }
    let slice = p.text.get(start_off..end_off)?;
    if slice.contains(wordcraft_doc::para::OBJ) {
        return None;
    }
    Some((start_off, end_off, trailing_spaces, slice.to_string()))
}

fn translate_text_with_fallback(text: &str, target: &str) -> Option<(String, String)> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let bounded = truncate_utf8(text, MAX_CLI_INPUT_BYTES);
        if let Some(res) = call_persistent_api(&[
            ("v1.translate.configure", json!({ "enabled": true, "target_lang": target, "allow_remote": false })),
            ("v1.translate.live", json!({ "text": bounded, "target_lang": target, "apply": false })),
        ]) && let Some(out) = res.get("translated_text").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
        {
            let provider = res.get("provider").and_then(Value::as_str).unwrap_or("grammarcraft-api").to_string();
            return Some((out.to_string(), provider));
        }
    }
    if let Some(cli) = run_cli_json(&["translate", "--target", target, "--stdin", "--format", "json"], text)
        && let Some(out) = cli.get("translated_text").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    {
        let provider = cli.get("provider").and_then(Value::as_str).unwrap_or("grammarcraft-cli").to_string();
        return Some((out.to_string(), provider));
    }
    builtin_phrasebook_translate(text, target).map(|out| (out, "wordcraft-phrasebook".to_string()))
}

fn builtin_phrasebook_translate(text: &str, target: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let target_base = match target {
        "pt-BR" => "pt",
        "en" => "en",
        "es" => "es",
        _ => return None,
    };
    let after_open = trimmed.strip_prefix('¿').or_else(|| trimmed.strip_prefix('¡')).unwrap_or(trimmed);
    let mut end = after_open.len();
    while let Some(ch) = after_open.get(..end).and_then(|s| s.chars().next_back()) {
        if matches!(ch, '.' | '!' | '?') {
            end = end.saturating_sub(ch.len_utf8());
        } else {
            break;
        }
    }
    let core = after_open.get(..end).unwrap_or("").trim();
    let trailing_punct = after_open.get(end..).unwrap_or("");
    if core.is_empty() {
        return None;
    }

    let lower = core.to_lowercase();
    let entry = PHRASEBOOK
        .iter()
        .find(|e| (target_base != "pt" && e.pt == lower) || (target_base != "en" && e.en == lower) || (target_base != "es" && e.es == lower))?;
    let raw_target = match target_base {
        "pt" => entry.pt,
        "en" => entry.en,
        "es" => entry.es,
        _ => return None,
    };
    let cased = match_initial_case(core, raw_target);
    let mut out = String::with_capacity(cased.len() + trailing_punct.len() + 2);
    if target_base == "es" {
        if trailing_punct.contains('?') {
            out.push('¿');
        } else if trailing_punct.contains('!') {
            out.push('¡');
        }
    }
    out.push_str(&cased);
    out.push_str(trailing_punct);
    Some(out)
}

fn match_initial_case(original: &str, replacement: &str) -> String {
    if original.chars().next().is_some_and(char::is_uppercase) {
        let mut chars = replacement.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        }
    } else {
        replacement.to_owned()
    }
}

pub(super) fn export_style_guide(s: &mut Session, v: &Value) -> CmdResult {
    let payload = build_style_guide_export_payload(s);
    let json_str = serde_json::to_string_pretty(&payload).map_err(|e| CmdError::Failed(format!("failed to serialize style guide: {e}")))?;
    if json_str.len() > MAX_STYLE_GUIDE_JSON_BYTES {
        return Err(CmdError::Failed("style guide exceeds maximum JSON size".into()));
    }

    if let Some(path) = validate_opt_path(v, "path")? {
        crate::file_access::check_write(&path).map_err(CmdError::Params)?;
        crate::io::write_file(&path, json_str.as_bytes()).map_err(CmdError::Failed)?;
    }

    let name = payload.get("name").and_then(Value::as_str).unwrap_or("WordCraft Style Guide");
    let rule_count = payload.get("rules").and_then(Value::as_array).map_or(0, Vec::len);
    Ok(json!({
        "json": json_str,
        "name": name,
        "ruleCount": rule_count,
    }))
}

pub(super) fn import_style_guide(s: &mut Session, v: &Value) -> CmdResult {
    let raw = read_style_guide_input(v)?;
    if raw.len() > MAX_STYLE_GUIDE_JSON_BYTES {
        return Err(CmdError::Params(format!("style guide JSON exceeds {MAX_STYLE_GUIDE_JSON_BYTES} bytes")));
    }
    let parsed: Value = serde_json::from_str(&raw).map_err(|e| CmdError::Params(format!("invalid style guide JSON: {e}")))?;
    if !parsed.is_object() {
        return Err(CmdError::Params("style guide JSON must be an object".into()));
    }
    if parsed.get("version").and_then(Value::as_u64) != Some(1) {
        return Err(CmdError::Params("style guide `version` must be 1".into()));
    }

    let preset = validate_opt_enum(&parsed, "preset", &["default", "academic", "technical", "marketing", "concise"])?;
    let audience = validate_opt_enum(&parsed, "audience", &["general", "specialized", "technical_executive"])?;
    let formality = validate_opt_enum(&parsed, "formality", &["informal", "neutral", "formal"])?;
    let guide = parse_style_guide_data(&parsed)?;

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
    let name = guide.name.clone();
    let rule_count = guide.rules.len();
    s.writing_prefs.style_guide = Some(guide);

    let canonical = serde_json::to_string_pretty(&build_style_guide_export_payload(s))
        .map_err(|e| CmdError::Failed(format!("failed to serialize style guide: {e}")))?;

    Ok(json!({
        "name": name,
        "ruleCount": rule_count,
        "json": canonical,
    }))
}

pub(super) fn clear_style_guide(s: &mut Session, _v: &Value) -> CmdResult {
    s.writing_prefs.style_guide = None;
    Ok(s.writing_prefs.to_json())
}

fn validate_opt_path(v: &Value, key: &str) -> Result<Option<String>, CmdError> {
    let Some(raw) = v.get(key) else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    let Some(s) = raw.as_str() else {
        return Err(CmdError::Params(format!("`{key}` must be a string")));
    };
    if s.trim().is_empty() || s.contains('\0') {
        return Err(CmdError::Params(format!("`{key}` must be a non-empty valid path")));
    }
    Ok(Some(s.to_string()))
}

fn read_style_guide_input(v: &Value) -> Result<String, CmdError> {
    if let Some(raw_val) = v.get("json").filter(|val| !val.is_null()) {
        let Some(text) = raw_val.as_str() else {
            return Err(CmdError::Params("`json` must be a string".into()));
        };
        return Ok(text.to_string());
    }
    let Some(path) = validate_opt_path(v, "path")? else {
        return Err(CmdError::Params("`json` or `path` is required".into()));
    };
    crate::file_access::check_read(&path).map_err(CmdError::Params)?;
    let bytes = crate::io::read_file_capped(&path, MAX_STYLE_GUIDE_JSON_BYTES as u64, "style guide").map_err(CmdError::Failed)?;
    String::from_utf8(bytes).map_err(|_| CmdError::Params("style guide file must be valid UTF-8".into()))
}

fn build_style_guide_export_payload(s: &Session) -> Value {
    let (name, rules): (String, Vec<StyleGuideRule>) = match &s.writing_prefs.style_guide {
        Some(sg) => (sg.name.clone(), sg.rules.clone()),
        None => (format!("WordCraft ({})", s.writing_prefs.preset), Vec::new()),
    };
    json!({
        "version": 1,
        "name": name,
        "preset": s.writing_prefs.preset,
        "audience": s.writing_prefs.audience,
        "formality": s.writing_prefs.formality,
        "rules": rules,
    })
}

fn parse_style_guide_data(parsed: &Value) -> Result<StyleGuideData, CmdError> {
    let name = match parsed.get("name") {
        None | Some(Value::Null) => "Imported Style Guide".to_string(),
        Some(v) => {
            let s = v.as_str().ok_or_else(|| CmdError::Params("style guide `name` must be a string".into()))?.trim();
            if s.is_empty() { "Imported Style Guide".to_string() } else { truncate_utf8(s, MAX_STYLE_PATTERN_BYTES).to_string() }
        }
    };
    let raw_rules = parsed.get("rules").and_then(Value::as_array).ok_or_else(|| CmdError::Params("style guide `rules` must be an array".into()))?;
    if raw_rules.len() > MAX_STYLE_RULES {
        return Err(CmdError::Params(format!("style guide supports at most {MAX_STYLE_RULES} rules")));
    }

    let mut rules = Vec::with_capacity(raw_rules.len());
    for (idx, item) in raw_rules.iter().enumerate() {
        rules.push(parse_style_rule(idx, item)?);
    }
    Ok(StyleGuideData { name, rules })
}

fn parse_style_rule(idx: usize, item: &Value) -> Result<StyleGuideRule, CmdError> {
    if !item.is_object() {
        return Err(CmdError::Params(format!("rule {idx} must be a JSON object")));
    }
    let id = match item.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => truncate_utf8(s, 128).to_string(),
        None => format!("rule-{}", idx.saturating_add(1)),
    };

    if let Some(kind_obj) = item.get("kind").and_then(Value::as_object) {
        return parse_grammarcraft_core_rule(idx, id, kind_obj);
    }

    let kind = item.get("kind").and_then(Value::as_str).ok_or_else(|| CmdError::Params(format!("rule {idx} requires `kind`")))?;
    if !matches!(kind, "preferred_term" | "forbidden_pattern") {
        return Err(CmdError::Params(format!("rule {idx} has invalid `kind` {kind:?}")));
    }
    let pattern = bounded_rule_str(item.get("pattern"), "pattern", idx, true)?;
    let replacement = bounded_rule_str(item.get("replacement"), "replacement", idx, false)?;
    let message = bounded_rule_str(item.get("message"), "message", idx, false)?;
    let title = match item.get("title").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => truncate_utf8(t, MAX_STYLE_PATTERN_BYTES).to_string(),
        None => default_rule_title(kind, &pattern),
    };
    let case_sensitive = item.get("case_sensitive").or_else(|| item.get("caseSensitive")).and_then(Value::as_bool).unwrap_or(false);

    Ok(StyleGuideRule { id, title, kind: kind.to_string(), pattern, replacement, message, case_sensitive })
}

fn parse_grammarcraft_core_rule(idx: usize, id: String, kind_obj: &serde_json::Map<String, Value>) -> Result<StyleGuideRule, CmdError> {
    let kind_type = kind_obj.get("type").and_then(Value::as_str).ok_or_else(|| CmdError::Params(format!("rule {idx} `kind.type` required")))?;
    let val = Value::Object(kind_obj.clone());
    match kind_type {
        "preferred_term" => {
            let pattern = bounded_rule_str(val.get("discouraged"), "discouraged", idx, true)?;
            let replacement = bounded_rule_str(val.get("preferred"), "preferred", idx, false)?;
            let message = bounded_rule_str(val.get("rationale"), "rationale", idx, false)?;
            Ok(StyleGuideRule {
                id,
                title: format!("Prefer \"{replacement}\""),
                kind: "preferred_term".into(),
                pattern,
                replacement,
                message,
                case_sensitive: false,
            })
        }
        "brand_casing" => {
            let exact = bounded_rule_str(val.get("exact"), "exact", idx, true)?;
            let message = bounded_rule_str(val.get("rationale"), "rationale", idx, false)?;
            Ok(StyleGuideRule {
                id,
                title: format!("Brand casing: {exact}"),
                kind: "preferred_term".into(),
                pattern: exact.clone(),
                replacement: exact,
                message,
                case_sensitive: false,
            })
        }
        "pattern_rule" => {
            let pattern = bounded_rule_str(val.get("pattern"), "pattern", idx, true)?;
            let replacement = bounded_rule_str(val.get("replacement"), "replacement", idx, false)?;
            let message = bounded_rule_str(val.get("rationale"), "rationale", idx, false)?;
            Ok(StyleGuideRule {
                id,
                title: format!("Avoid \"{pattern}\""),
                kind: "forbidden_pattern".into(),
                pattern,
                replacement,
                message,
                case_sensitive: false,
            })
        }
        _ => Err(CmdError::Params(format!("rule {idx} has unsupported `kind.type` {kind_type:?}"))),
    }
}

fn bounded_rule_str(raw: Option<&Value>, field: &str, idx: usize, required_non_empty: bool) -> Result<String, CmdError> {
    let Some(val) = raw.filter(|v| !v.is_null()) else {
        if required_non_empty {
            return Err(CmdError::Params(format!("rule {idx} requires non-empty `{field}`")));
        }
        return Ok(String::new());
    };
    let Some(s) = val.as_str() else {
        return Err(CmdError::Params(format!("rule {idx} `{field}` must be a string")));
    };
    let trimmed = s.trim();
    if required_non_empty && trimmed.is_empty() {
        return Err(CmdError::Params(format!("rule {idx} `{field}` must not be empty")));
    }
    if trimmed.len() > MAX_STYLE_PATTERN_BYTES {
        return Err(CmdError::Params(format!("rule {idx} `{field}` exceeds {MAX_STYLE_PATTERN_BYTES} bytes")));
    }
    Ok(trimmed.to_string())
}

fn default_rule_title(kind: &str, pattern: &str) -> String {
    if kind == "forbidden_pattern" { format!("Avoid \"{pattern}\"") } else { format!("Style: \"{pattern}\"") }
}

fn append_style_guide_issues(s: &Session, body: &CollectedBody, issues: &mut Vec<Value>, counts: &mut IssueCounts) -> usize {
    let Some(guide) = &s.writing_prefs.style_guide else {
        return 0;
    };
    if guide.rules.is_empty() || issues.len() >= MAX_OVERVIEW_ISSUES {
        return 0;
    }

    let mut added = 0usize;
    'outer: for slice in &body.slices {
        let Some(p) = s.doc.para(StoryRef::Body, &slice.path) else {
            continue;
        };
        if p.text.is_empty() || p.text.len() > 100_000 {
            continue;
        }
        for rule in &guide.rules {
            for (start, end) in find_rule_matches(&p.text, rule) {
                if issues.len() >= MAX_OVERVIEW_ISSUES {
                    break 'outer;
                }
                let matched = p.text.get(start..end).unwrap_or("");
                if rule.kind == "preferred_term" && !rule.replacement.is_empty() && matched == rule.replacement {
                    continue;
                }
                let start_pos = Pos { story: StoryRef::Body, path: slice.path.clone(), off: start };
                let end_pos = Pos { story: StoryRef::Body, path: slice.path.clone(), off: end };
                let suggestions = if rule.replacement.is_empty() { Vec::new() } else { vec![rule.replacement.clone()] };
                let title = if rule.title.is_empty() { default_rule_title(&rule.kind, &rule.pattern) } else { rule.title.clone() };
                let explanation = if rule.message.is_empty() {
                    if rule.replacement.is_empty() {
                        format!("Avoid using \"{matched}\".")
                    } else {
                        format!("Prefer \"{}\" instead of \"{matched}\".", rule.replacement)
                    }
                } else {
                    rule.message.clone()
                };

                counts.record("style");
                added = added.saturating_add(1);
                issues.push(json!({
                    "category": "style",
                    "severity": "suggestion",
                    "ruleId": format!("style.guide.{}", rule.id),
                    "title": title,
                    "explanation": explanation,
                    "text": matched,
                    "suggestions": suggestions,
                    "start": pos_json(&start_pos),
                    "end": pos_json(&end_pos),
                }));
            }
        }
    }
    added
}

fn find_rule_matches(text: &str, rule: &StyleGuideRule) -> Vec<(usize, usize)> {
    let pat = rule.pattern.as_str();
    if pat.is_empty() || text.len() < pat.len() {
        return Vec::new();
    }
    if rule.case_sensitive {
        find_exact_matches(text, pat)
    } else if pat.is_ascii() {
        find_ascii_ci_matches(text, pat)
    } else {
        find_unicode_ci_matches(text, pat)
    }
}

fn find_exact_matches(text: &str, pat: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = text.get(cursor..).and_then(|s| s.find(pat)) {
        let start = cursor.saturating_add(rel);
        let end = start.saturating_add(pat.len());
        if is_style_boundary(text, pat, start, end) {
            out.push((start, end));
            cursor = end;
        } else {
            cursor = advance_one_char(text, start);
        }
    }
    out
}

fn find_ascii_ci_matches(text: &str, pat: &str) -> Vec<(usize, usize)> {
    let hay = text.as_bytes();
    let needle = pat.as_bytes();
    let nlen = needle.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i.saturating_add(nlen) <= hay.len() {
        if let Some(slice) = hay.get(i..i + nlen)
            && slice.eq_ignore_ascii_case(needle)
            && text.is_char_boundary(i)
            && text.is_char_boundary(i + nlen)
            && is_style_boundary(text, pat, i, i + nlen)
        {
            out.push((i, i + nlen));
            i += nlen;
            continue;
        }
        i = advance_one_char(text, i);
    }
    out
}

fn find_unicode_ci_matches(text: &str, pat: &str) -> Vec<(usize, usize)> {
    let text_chars: Vec<(usize, char)> = text.char_indices().collect();
    let pat_lower: Vec<char> = pat.chars().flat_map(char::to_lowercase).collect();
    if pat_lower.is_empty() || text_chars.len() < pat_lower.len() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut idx = 0usize;
    while idx < text_chars.len() {
        if let Some(end_idx) = match_chars_ci(&text_chars, idx, &pat_lower)
            && let Some(&(start, _)) = text_chars.get(idx)
        {
            let end = text_chars.get(end_idx).map_or(text.len(), |&(off, _)| off);
            if is_style_boundary(text, pat, start, end) {
                out.push((start, end));
                idx = end_idx;
                continue;
            }
        }
        idx = idx.saturating_add(1);
    }
    out
}

fn match_chars_ci(text_chars: &[(usize, char)], start_idx: usize, pat_lower: &[char]) -> Option<usize> {
    let mut t_idx = start_idx;
    let mut p_idx = 0usize;
    while p_idx < pat_lower.len() {
        let &(_, ch) = text_chars.get(t_idx)?;
        for lc in ch.to_lowercase() {
            if pat_lower.get(p_idx) != Some(&lc) {
                return None;
            }
            p_idx = p_idx.saturating_add(1);
        }
        t_idx = t_idx.saturating_add(1);
    }
    Some(t_idx)
}

fn advance_one_char(text: &str, off: usize) -> usize {
    text.get(off..).and_then(|s| s.chars().next()).map_or(text.len(), |c| off.saturating_add(c.len_utf8()))
}

fn is_style_boundary(text: &str, pat: &str, start: usize, end: usize) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    if pat.chars().next().is_some_and(is_word) && text.get(..start).and_then(|s| s.chars().next_back()).is_some_and(is_word) {
        return false;
    }
    if pat.chars().next_back().is_some_and(is_word) && text.get(end..).and_then(|s| s.chars().next()).is_some_and(is_word) {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use wordcraft_doc::Document;

    #[test]
    fn writing_prefs_validates_presets_and_rejects_invalid_values() {
        let mut s = Session::new(Document::new());
        let initial = s.run("review.writingPrefs", &json!({})).unwrap();
        assert_eq!(initial["audience"], "general");
        assert_eq!(initial["formality"], "neutral");
        assert_eq!(initial["preset"], "default");
        assert_eq!(initial["realtime"], true);
        assert_eq!(initial["liveTranslate"], "off");
        assert_eq!(initial["styleGuide"], Value::Null);

        let academic = s.run("review.writingPrefs", &json!({"preset": "academic", "liveTranslate": "PT-br"})).unwrap();
        assert_eq!(academic["preset"], "academic");
        assert_eq!(academic["audience"], "specialized");
        assert_eq!(academic["formality"], "formal");
        assert_eq!(academic["liveTranslate"], "pt-BR");

        let tech = s.run("review.writingPrefs", &json!({"preset": "technical", "realtime": false, "liveTranslate": "ES"})).unwrap();
        assert_eq!(tech["audience"], "technical_executive");
        assert_eq!(tech["formality"], "neutral");
        assert_eq!(tech["realtime"], false);
        assert_eq!(tech["liveTranslate"], "es");
        assert_eq!(s.undo_depth(), 0, "review.writingPrefs must stay pure");

        for bad in [
            json!({"audience": "aliens"}),
            json!({"formality": "royal"}),
            json!({"preset": "poetry"}),
            json!({"realtime": "yes"}),
            json!({"liveTranslate": "fr-FR"}),
        ] {
            assert!(matches!(s.run("review.writingPrefs", &bad), Err(CmdError::Params(_))), "expected Params error for {bad}");
        }
        let after_err = s.run("review.writingPrefs", &json!({})).unwrap();
        assert_eq!(after_err, tech, "rejected calls must leave prefs intact");
    }

    #[test]
    fn editor_overview_computes_readability_counts_and_style_guide() {
        let mut s = Session::new(Document::from_text("The brwn fox jumps over the lazy dog."));
        s.run(
            "review.importStyleGuide",
            &json!({
                "json": json!({
                    "version": 1,
                    "name": "House Style",
                    "rules": [{
                        "id": "prefer-energetic",
                        "title": "Use vivid adjective",
                        "kind": "preferred_term",
                        "pattern": "lazy",
                        "replacement": "energetic",
                        "message": "Prefer energetic."
                    }]
                }).to_string()
            }),
        )
        .unwrap();

        let overview = s.run("review.editorOverview", &json!({})).unwrap();
        assert!(matches!(overview["engine"].as_str(), Some("wordcraft-proof" | "grammarcraft-cli")));
        assert!(overview["fleschEase"].as_f64().is_some_and(|v| v.is_finite() && v > 0.0));
        assert!(overview["readingMinutes"].as_f64().is_some_and(|v| v.is_finite() && v > 0.0));
        assert_eq!(overview["prefs"]["styleGuide"]["name"], "House Style");
        assert_eq!(overview["prefs"]["styleGuide"]["ruleCount"], 1);

        let issues = overview["issues"].as_array().unwrap();
        assert_eq!(overview["counts"]["total"].as_u64(), Some(issues.len() as u64));
        let sum = overview["counts"]["spelling"].as_u64().unwrap()
            + overview["counts"]["grammar"].as_u64().unwrap()
            + overview["counts"]["clarity"].as_u64().unwrap()
            + overview["counts"]["style"].as_u64().unwrap();
        assert_eq!(sum, overview["counts"]["total"].as_u64().unwrap());
        assert!(issues.iter().any(|i| i["category"] == "spelling" && i["text"] == "brwn"));
        assert!(issues.iter().any(|i| i["ruleId"] == "style.guide.prefer-energetic" && i["text"] == "lazy"));

        // Deterministic built-in fallback check regardless of PATH.
        let builtin = build_builtin_overview(&s, &collect_body(&s));
        assert_eq!(builtin["engine"], "wordcraft-proof");
        assert!(builtin["issues"].as_array().unwrap().iter().any(|i| i["ruleId"] == "style.guide.prefer-energetic"));
    }

    #[test]
    fn apply_editor_fix_and_batch_apply_all_support_utf8_and_single_undo() {
        let mut s = Session::new(Document::from_text("Olá brwn café."));
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 5}, "focus": {"block": 0, "off": 9}})).unwrap();
        s.run("format.bold", &json!({"value": true})).unwrap();

        // Invalid ranges rejected.
        assert!(matches!(
            s.run("review.applyEditorFix", &json!({"start": {"block": 0, "off": 9}, "end": {"block": 0, "off": 5}, "replacement": "x"})),
            Err(CmdError::Params(_))
        ));
        assert!(matches!(
            s.run("review.applyEditorFix", &json!({"start": {"block": 9, "off": 0}, "end": {"block": 9, "off": 1}, "replacement": "x"})),
            Err(CmdError::Params(_))
        ));

        s.run("review.applyEditorFix", &json!({"start": {"block": 0, "off": 5}, "end": {"block": 0, "off": 9}, "replacement": "brown"})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Olá brown café.");
        let para = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
        assert_eq!(para.props_of_char(5).bold, Some(true), "formatting preserved");
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Olá brwn café.");

        // Batch apply across two paragraphs inside one undo step.
        let mut batch = Session::new(Document::from_text("A brwn fox.\nThe brwn dog."));
        batch
            .run(
                "review.importStyleGuide",
                &json!({
                    "json": json!({
                        "version": 1,
                        "name": "Batch Style",
                        "rules": [
                            {"id": "swap-brwn", "kind": "preferred_term", "pattern": "brwn", "replacement": "brown"},
                            {"id": "swap-fox", "kind": "preferred_term", "pattern": "fox", "replacement": "cat"}
                        ]
                    }).to_string()
                }),
            )
            .unwrap();
        let depth_before = batch.undo_depth();
        let res = batch.run("review.applyAllEditorFixes", &json!({"category": "style"})).unwrap();
        assert_eq!(res["applied"], 3);
        assert_eq!(batch.doc.plain_text(StoryRef::Body), "A brown cat.\nThe brown dog.");
        assert_eq!(batch.undo_depth(), depth_before + 1, "batch fixes collapse into one undo step");
        batch.run("edit.undo", &json!({})).unwrap();
        assert_eq!(batch.doc.plain_text(StoryRef::Body), "A brwn fox.\nThe brwn dog.");
    }

    #[test]
    fn style_guide_import_export_and_clear_validate_schema() {
        let mut s = Session::new(Document::new());
        let imported = s
            .run(
                "review.importStyleGuide",
                &json!({
                    "json": json!({
                        "version": 1,
                        "name": "Team Guide",
                        "preset": "academic",
                        "rules": [
                            {"id": "no-utilize", "kind": "preferred_term", "pattern": "utilize", "replacement": "use"},
                            {"id": "avoid-todo", "kind": "forbidden_pattern", "pattern": "TBD", "replacement": "", "case_sensitive": true}
                        ]
                    }).to_string()
                }),
            )
            .unwrap();
        assert_eq!(imported["name"], "Team Guide");
        assert_eq!(imported["ruleCount"], 2);
        assert_eq!(s.writing_prefs.preset, "academic");

        let exported = s.run("review.exportStyleGuide", &json!({})).unwrap();
        assert_eq!(exported["name"], "Team Guide");
        assert_eq!(exported["ruleCount"], 2);
        let round_trip: Value = serde_json::from_str(exported["json"].as_str().unwrap()).unwrap();
        assert_eq!(round_trip["version"], 1);
        assert_eq!(round_trip["rules"].as_array().unwrap().len(), 2);

        // Validation rejections.
        assert!(matches!(s.run("review.importStyleGuide", &json!({"json": "not json"})), Err(CmdError::Params(_))));
        assert!(matches!(s.run("review.importStyleGuide", &json!({"json": r#"{"version":2,"rules":[]}"#})), Err(CmdError::Params(_))));
        assert!(matches!(
            s.run("review.importStyleGuide", &json!({"json": r#"{"version":1,"rules":[{"id":"bad","kind":"preferred_term","pattern":"   "}]}"#})),
            Err(CmdError::Params(_))
        ));
        let oversized = "x".repeat(MAX_STYLE_GUIDE_JSON_BYTES + 1);
        assert!(matches!(s.run("review.importStyleGuide", &json!({"json": oversized})), Err(CmdError::Params(_))));
        assert!(matches!(s.run("review.exportStyleGuide", &json!({"path": ""})), Err(CmdError::Params(_))));

        let cleared = s.run("review.clearStyleGuide", &json!({})).unwrap();
        assert_eq!(cleared["styleGuide"], Value::Null);
        assert!(s.writing_prefs.style_guide.is_none());
    }

    #[test]
    fn translate_selection_and_live_translate_preserve_spaces_and_undo() {
        let mut s = Session::new(Document::from_text("Bom dia!"));
        // Refuses collapsed selection or "off" target.
        assert!(matches!(s.run("review.translateSelection", &json!({})), Err(CmdError::Params(_))));
        assert!(matches!(s.run("review.translateSelection", &json!({"target": "en"})), Err(CmdError::Params(_))));

        s.run("select.all", &json!({})).unwrap();
        let sel_res = s.run("review.translateSelection", &json!({"target": "en"})).unwrap();
        assert_eq!(sel_res["translated"], true);
        assert_eq!(sel_res["translatedText"], "Good morning!");
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Good morning!");
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Bom dia!");

        // Live translation when off returns translated: false.
        let mut live = Session::new(Document::from_text("Bom dia. "));
        live.run("caret.docEnd", &json!({})).unwrap();
        let off_res = live.run("review.translateLive", &json!({})).unwrap();
        assert_eq!(off_res["translated"], false);

        live.run("review.writingPrefs", &json!({"liveTranslate": "en"})).unwrap();
        let live_res = live.run("review.translateLive", &json!({})).unwrap();
        assert_eq!(live_res["translated"], true);
        assert_eq!(live_res["translatedText"], "Good morning.");
        assert_eq!(live.doc.plain_text(StoryRef::Body), "Good morning. ");
        assert_eq!(live.sel.focus.off, "Good morning. ".len(), "caret stays after trailing space");
        live.run("edit.undo", &json!({})).unwrap();
        assert_eq!(live.doc.plain_text(StoryRef::Body), "Bom dia. ");
    }

    #[test]
    fn build_cli_overview_maps_persistent_api_v1_review_check_shape() {
        let s = Session::new(Document::from_text("Teh cat slept."));
        let body = collect_body(&s);
        let v1_result = json!({
            "language_tag": "en-US",
            "score": { "score": 88 },
            "tone": { "dominant": [{ "kind": "neutral" }] },
            "issues": [{
                "rule_id": "spelling.typo",
                "category": "SpellingAndGrammar",
                "severity": "Warning",
                "span": { "start": 0, "end": 3 },
                "title": "Possible typo",
                "explanation": "Did you mean `The`?",
                "replacements": [{ "text": "The" }]
            }]
        });
        let overview = build_cli_overview(&s, &body, &v1_result).expect("mapped overview");
        assert_eq!(overview["engine"], "grammarcraft-cli");
        assert_eq!(overview["language"], "en-US");
        assert_eq!(overview["score"], 88);
        assert_eq!(overview["tone"], "neutral");
        let issues = overview["issues"].as_array().expect("issues");
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0]["text"], "Teh");
        assert_eq!(issues[0]["suggestions"], json!(["The"]));
    }
}
