//! Language-aware proofing task pane, laid out from black-box observation of Word on Windows.

use craft::behavior::{DisplayOrder, ItemSource};
use craft::theme::variant::Tone;
use craft::theme::{Emphasis, Variant};
use craft::ui::buttons::{Button, IconButton, ToggleButton};
use craft::ui::choice::Segmented;
use craft::ui::contract::{
    ActivateOn, Bind, CollectionEvent, Entry, Gap, Pad, Props as _, RowAlign, SelectMode, Show as _, ShowCollection as _, ShowContainer as _, Sizing,
};
use craft::ui::display::{Badge, Divider, Progress, Shade, Text};
use craft::ui::layout_components::{Row, Stack};
use craft::ui::list::{List, ListRow};
use craft::ui::menu::Menu;
use craft::ui::notices::Notice;
use craft::ui::style::{Span, SurfaceKind, TypeRole};
use craft::ui::text::TextField;
use egui::Ui;
use serde::Serialize;
use serde_json::{Value, json};
use wordcraft_doc::Path;
use wordcraft_engine::Selection;

use crate::WordApp;

/// Which mode the proofing task pane is currently showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProofingMode {
    #[default]
    StepByStep,
    Overview,
}

/// Issue category filter in the Writing Overview mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum IssueCategory {
    #[default]
    All,
    Spelling,
    Grammar,
    Clarity,
    Style,
}

impl IssueCategory {
    const fn index(self) -> usize {
        match self {
            Self::All => 0,
            Self::Spelling => 1,
            Self::Grammar => 2,
            Self::Clarity => 3,
            Self::Style => 4,
        }
    }

    const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Spelling,
            2 => Self::Grammar,
            3 => Self::Clarity,
            4 => Self::Style,
            _ => Self::All,
        }
    }

    fn matches(self, category: &str) -> bool {
        match self {
            Self::All => true,
            Self::Spelling => category.eq_ignore_ascii_case("spelling"),
            Self::Grammar => category.eq_ignore_ascii_case("grammar"),
            Self::Clarity => category.eq_ignore_ascii_case("clarity"),
            Self::Style => category.eq_ignore_ascii_case("style"),
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Spelling => "spelling",
            Self::Grammar => "grammar",
            Self::Clarity => "clarity",
            Self::Style => "style",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SpellingForm {
    issue: Value,
    replacement: String,
    message: String,
    context_before: String,
    context_after: String,
    manual: bool,
    mode: ProofingMode,
    overview: Option<Value>,
    overview_error: String,
    category: IssueCategory,
    #[serde(skip)]
    document: u64,
    #[serde(skip)]
    epoch: u64,
    #[serde(skip)]
    last_body_epoch: u64,
    #[serde(skip)]
    last_translated_epoch: u64,
    #[serde(skip)]
    skip_space_after_translate: Option<(Path, usize)>,
    #[serde(skip)]
    pending_refresh_at: Option<f64>,
    #[serde(skip)]
    selection: Selection,
    /// The suggestion row whose more-options menu is open.
    #[serde(skip)]
    menu_row: Option<usize>,
}

/// The suggestions as the rows of a list, keyed by position.
struct Suggestions<'a>(&'a [String]);

impl DisplayOrder<usize> for Suggestions<'_> {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn key(&self, at: usize) -> usize {
        at
    }

    fn index_of(&self, key: &usize) -> Option<usize> {
        (*key < self.0.len()).then_some(*key)
    }

    fn text(&self, at: usize) -> Option<std::borrow::Cow<'_, str>> {
        self.0.get(at).map(|name| std::borrow::Cow::Borrowed(name.as_str()))
    }
}

impl ItemSource<usize> for Suggestions<'_> {}

impl SpellingForm {
    pub fn new(app: &WordApp, issue: Value) -> Self {
        let replacement = issue.get("suggestions").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str).unwrap_or("").into();
        let (a, b) = app.session.sel.ordered();
        let para = app.session.doc.para_at(&a);
        let before = para.and_then(|p| p.text.get(..a.off)).unwrap_or("").rsplit(['.', '!', '?']).next().unwrap_or("").trim_start();
        let mut before: Vec<char> = before.chars().rev().take(90).collect();
        before.reverse();
        let after = para.and_then(|p| p.text.get(b.off..)).unwrap_or("").split_inclusive(['.', '!', '?']).next().unwrap_or("");
        Self {
            issue,
            replacement,
            message: String::new(),
            context_before: before.into_iter().collect(),
            context_after: after.chars().take(90).collect(),
            manual: false,
            mode: ProofingMode::StepByStep,
            overview: None,
            overview_error: String::new(),
            category: IssueCategory::All,
            document: app.session.document_id(),
            epoch: app.session.ime_body_epoch(),
            last_body_epoch: app.session.ime_body_epoch(),
            last_translated_epoch: app.session.ime_body_epoch(),
            skip_space_after_translate: None,
            pending_refresh_at: None,
            selection: app.session.sel.clone(),
            menu_row: None,
        }
    }

    /// Creates the proofing pane in Writing Overview mode (`review.editor`), fetching live metrics
    /// and categorized issues from `review.editorOverview`.
    pub fn new_editor(app: &mut WordApp) -> Self {
        let epoch = app.session.ime_body_epoch();
        let mut form = Self {
            issue: Value::Null,
            replacement: String::new(),
            message: String::new(),
            context_before: String::new(),
            context_after: String::new(),
            manual: false,
            mode: ProofingMode::Overview,
            overview: None,
            overview_error: String::new(),
            category: IssueCategory::All,
            document: app.session.document_id(),
            epoch,
            last_body_epoch: epoch,
            last_translated_epoch: epoch,
            skip_space_after_translate: None,
            pending_refresh_at: None,
            selection: app.session.sel.clone(),
            menu_row: None,
        };
        form.refresh_overview(app);
        form
    }

    /// Whether the proofing pane is currently in Writing Overview mode.
    pub(crate) fn is_overview(&self) -> bool {
        self.mode == ProofingMode::Overview
    }

    /// Records the current body epoch as already processed by live translation (anti-loop).
    pub(crate) fn sync_translated_epoch(&mut self, app: &WordApp) {
        self.last_translated_epoch = app.session.ime_body_epoch();
        self.skip_space_after_translate = None;
    }

    /// Updates cached overview state from an already computed `review.editorOverview` payload.
    pub(crate) fn apply_overview_payload(&mut self, app: &mut WordApp, overview: Value) {
        self.document = app.session.document_id();
        self.epoch = app.session.ime_body_epoch();
        self.last_body_epoch = self.epoch;
        self.pending_refresh_at = None;
        self.selection = app.session.sel.clone();
        app.update_cached_overview(overview.clone());
        self.overview = Some(overview);
        self.overview_error.clear();
    }

    /// Refreshes the Writing Overview payload via `review.editorOverview`.
    pub fn refresh_overview(&mut self, app: &mut WordApp) {
        self.document = app.session.document_id();
        self.epoch = app.session.ime_body_epoch();
        self.last_body_epoch = self.epoch;
        self.pending_refresh_at = None;
        self.selection = app.session.sel.clone();
        match app.execute("review.editorOverview", json!({})) {
            Ok(overview) => {
                app.update_cached_overview(overview.clone());
                self.overview = Some(overview);
                self.overview_error.clear();
            }
            Err(e) => {
                self.overview_error = e;
            }
        }
    }

    fn done(&self) -> bool {
        self.issue.get("done").and_then(Value::as_bool) == Some(true)
    }

    #[cfg(test)]
    pub(crate) fn content_text(&self) -> Vec<String> {
        let mut text: Vec<String> =
            self.issue.get("suggestions").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
        text.push(format!("{}{}{}", self.context_before, self.issue.get("text").and_then(Value::as_str).unwrap_or(""), self.context_after));
        if let Some(ov) = &self.overview {
            for key in ["language", "tone"] {
                if let Some(s) = ov.get(key).and_then(Value::as_str)
                    && !s.is_empty()
                {
                    text.push(s.to_owned());
                }
            }
            if let Some(name) = ov.get("prefs").and_then(|p| p.get("styleGuide")).and_then(|sg| sg.get("name")).and_then(Value::as_str)
                && !name.is_empty()
            {
                text.push(name.to_owned());
            }
            for issue in ov.get("issues").and_then(Value::as_array).into_iter().flatten() {
                for key in ["title", "explanation", "text", "ruleId", "category", "severity"] {
                    if let Some(s) = issue.get(key).and_then(Value::as_str)
                        && !s.is_empty()
                    {
                        text.push(s.to_owned());
                    }
                }
                for s in issue.get("suggestions").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                    text.push(s.to_owned());
                }
            }
        }
        text
    }

    fn current(&self, app: &mut WordApp) -> bool {
        self.document == app.session.document_id()
            && self.epoch == app.session.ime_body_epoch()
            && self.selection == app.session.sel
            && app.session.run("review.suggestions", &json!({})).ok().as_ref() == Some(&self.issue)
    }

    fn next(&mut self, app: &mut WordApp, wrap: bool) {
        match app.execute("review.spelling", json!({"wrap": wrap})) {
            Ok(issue) => *self = Self::new(app, issue),
            Err(e) => self.message = e,
        }
    }

    fn act(&mut self, app: &mut WordApp, command: Option<&str>) {
        if !self.current(app) {
            self.message = tl!("The document or selection changed. Check again to continue.").into();
            return;
        }
        if let Some(command) = command {
            let params = if command == "review.applySuggestion" { json!({"text": self.replacement}) } else { json!({}) };
            if let Err(e) = app.run(command, params) {
                self.message = e;
                return;
            }
        }
        self.next(app, false);
    }
}

/// What the user asked for in one pass; it runs after the components are drawn, so the body never
/// holds the form while a component does.
enum Ask {
    CheckAgain,
    ReadAloud,
    Change(String),
    Manual(String),
    AddToAutoCorrect(String),
    AutoCorrectOptions,
    IgnoreOnce,
    IgnoreAll,
    AddToDictionary,
    ChangeTyped,
}

/// The more-options menu rows of a suggestion.
const MORE_CHANGE: u8 = 0;
const MORE_ADD: u8 = 1;
const MORE_OPTIONS: u8 = 2;

/// The shared task-pane host supplies the title, menu, Close button, docking and keyboard routing.
pub fn show(app: &mut WordApp, ui: &mut Ui) {
    // The form leaves the app while the body runs, so the body can call `app.run`.
    let Some(mut form) = app.spelling_review.take() else { return };
    match form.mode {
        ProofingMode::StepByStep => {
            Stack::new().show(ui, |ui, _| body(app, ui, &mut form));
        }
        ProofingMode::Overview => {
            Stack::new().fill_width().gap(Gap::Stack).show(ui, |ui, _| overview_body(app, ui, &mut form));
        }
    }
    app.spelling_review = Some(form);
}

fn body(app: &mut WordApp, ui: &mut Ui, form: &mut SpellingForm) {
    let mut switch_to_overview = false;
    Row::new().fill_width().align(RowAlign::End).show(ui, |ui, _| {
        if Button::new(tl!("Writing Overview")).id_salt("proofing_overview_toggle").show(ui).clicked() {
            switch_to_overview = true;
        }
    });
    if switch_to_overview {
        *form = SpellingForm::new_editor(app);
        return;
    }
    if form.done() {
        Notice::new(Tone::Good, tl!("The spelling and grammar check is complete.")).show(ui);
        if Button::new(tl!("Check Again")).show(ui).clicked() {
            form.next(app, true);
        }
        return;
    }
    let spelling = form.issue.get("kind").and_then(Value::as_str) == Some("spelling");
    let lang = form.issue.get("lang").and_then(Value::as_str).unwrap_or("").to_string();
    let heading = Text::new(tl!(if spelling { "Spelling" } else { "Grammar" })).role(TypeRole::Heading);
    if lang.is_empty() {
        heading.show(ui);
    } else {
        heading.tooltip(lang).show(ui);
    }
    let message = if spelling { tl!("Not in Dictionary") } else { tl!(form.issue.get("message").and_then(Value::as_str).unwrap_or("")) };
    Text::new(message.to_owned()).shade(Shade::Muted).show(ui);

    let mut ask: Option<Ask> = None;
    let flagged = form.issue.get("text").and_then(Value::as_str).unwrap_or("").to_string();
    let spans = vec![
        Span::new(form.context_before.clone()),
        Span::new(flagged.clone()).flag(if spelling { Tone::Bad } else { Tone::Info }),
        Span::new(form.context_after.clone()),
    ];
    Row::new().show(ui, |ui, _| {
        Text::styled(spans.clone()).show(ui);
        // PLAN: assumed IconSpec::svg("readAloud") from WORDCRAFT_ICONS (rb.A7, ribbon-w13); the icon is registered by name
        if IconButton::new(crate::icons::spec("readAloud")).label(tl!("Read Aloud")).show(ui).clicked() {
            ask = Some(Ask::ReadAloud);
        }
    });

    Text::new(tl!("Suggestions")).shade(Shade::Muted).show(ui);
    let suggestions: Vec<String> =
        form.issue.get("suggestions").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    if suggestions.is_empty() {
        Text::new(tl!("(no suggestions)")).italic().show(ui);
    } else {
        // A click applies that suggestion; its more-options menu acts on that suggestion alone.
        let source = Suggestions(&suggestions);
        let listed = List::<usize>::new(tl!("Suggestions"))
            .row_menu()
            // One click applies a suggestion; a collection activates on a double-click or Enter unless told.
            .select(SelectMode::None)
            .activate(ActivateOn::Click)
            // The pane scrolls, so the list takes its few rows' full height instead of owning a second scroll.
            .natural_height(true)
            .show_items(ui, &source, &mut |key, _| ListRow::new(suggestions.get(*key).cloned().unwrap_or_default()));
        for event in &listed.events {
            match event {
                CollectionEvent::Activate(key) => {
                    if let Some(suggestion) = suggestions.get(*key) {
                        ask = Some(Ask::Change(suggestion.clone()));
                    }
                }
                CollectionEvent::ContextMenu(request) => form.menu_row = Some(request.key),
                _ => {}
            }
        }
        if let Some(row) = form.menu_row {
            let mut entries = vec![Entry::new(MORE_CHANGE, tl!("Change…"))];
            if spelling {
                entries.push(Entry::new(MORE_ADD, tl!("Add to AutoCorrect")));
            }
            entries.push(Entry::new(MORE_OPTIONS, tl!("AutoCorrect Options…")));
            let target = suggestions.get(row).cloned().unwrap_or_default();
            let menu = Menu::context(tl!("More options"), &listed.response).pick(ui, &entries);
            match menu.picked {
                Some(MORE_CHANGE) => ask = Some(Ask::Manual(target)),
                Some(MORE_ADD) => ask = Some(Ask::AddToAutoCorrect(target)),
                Some(MORE_OPTIONS) => ask = Some(Ask::AutoCorrectOptions),
                _ => {}
            }
            if menu.closed.is_some() {
                form.menu_row = None;
            }
        }
    }

    Row::new().show(ui, |ui, _| {
        if Button::new(tl!("Ignore Once")).show(ui).clicked() {
            ask = Some(Ask::IgnoreOnce);
        }
        if spelling && Button::new(tl!("Ignore All")).show(ui).clicked() {
            ask = Some(Ask::IgnoreAll);
        }
        if spelling && Button::new(tl!("Add to Dictionary")).show(ui).clicked() {
            ask = Some(Ask::AddToDictionary);
        }
        if suggestions.is_empty() && Button::new(tl!("Change…")).show(ui).clicked() {
            ask = Some(Ask::Manual(String::new()));
        }
    });

    if form.manual {
        let typed = TextField::new(tl!("Change to:"), Bind::given(form.replacement.clone())).limit(1024).show(ui);
        if let Some(text) = typed.events.committed() {
            form.replacement.clone_from(text);
        }
        if Button::new(tl!("Change")).show(ui).clicked() {
            ask = Some(Ask::ChangeTyped);
        }
    }
    if !form.message.is_empty() {
        Notice::new(Tone::Bad, form.message.clone()).show(ui);
        if Button::new(tl!("Check Again")).show(ui).clicked() {
            ask = Some(Ask::CheckAgain);
        }
    }

    let Some(ask) = ask else { return };
    match ask {
        Ask::CheckAgain => form.next(app, true),
        Ask::ReadAloud => {
            if form.current(app) {
                if let Err(e) = app.run("review.readAloud", json!({})) {
                    form.message = e;
                }
            } else {
                form.message = tl!("The document or selection changed. Check again to continue.").into();
            }
        }
        Ask::Change(suggestion) => {
            form.replacement = suggestion;
            form.act(app, Some("review.applySuggestion"));
        }
        Ask::Manual(suggestion) => {
            if !suggestion.is_empty() {
                form.replacement = suggestion;
            }
            form.manual = true;
        }
        Ask::AddToAutoCorrect(suggestion) => {
            let params = json!({"add": {"from": flagged, "to": suggestion}});
            if form.current(app) {
                if let Err(e) = app.run("tools.autocorrect", params) {
                    form.message = e;
                }
            } else {
                form.message = tl!("The document or selection changed. Check again to continue.").into();
            }
        }
        Ask::AutoCorrectOptions => {
            let _ = app.run("tools.autocorrect", json!({}));
        }
        Ask::IgnoreOnce => form.act(app, None),
        Ask::IgnoreAll => form.act(app, Some("review.ignoreAll")),
        Ask::AddToDictionary => form.act(app, Some("review.addToDictionary")),
        Ask::ChangeTyped => form.act(app, Some("review.applySuggestion")),
    }
}

enum OverviewAsk {
    Refresh,
    SwitchToStepByStep,
    ApplyAll,
    SetRealtime(bool),
    SetLiveTranslate(String),
    TranslateSelection,
    Jump { start: Value, end: Value },
    ApplyFix { start: Value, end: Value, replacement: String },
}

const LIVE_TRANSLATE_OPTS: [(&str, &str); 4] = [("off", "Off"), ("en", "EN"), ("pt-BR", "PT-BR"), ("es", "ES")];

fn live_translate_label(raw: &str) -> &'static str {
    match raw {
        "en" => tl!("EN"),
        "pt-BR" => tl!("PT-BR"),
        "es" => tl!("ES"),
        _ => tl!("Off"),
    }
}

fn caret_ends_sentence(app: &WordApp, skip_space: Option<&(Path, usize)>) -> bool {
    if !app.session.sel.is_collapsed() {
        return false;
    }
    let pos = &app.session.sel.focus;
    let Some(para) = app.session.doc.para_at(pos) else {
        return false;
    };
    let Some(before) = para.text.get(..pos.off) else {
        return false;
    };
    if let Some((skip_path, skip_off)) = skip_space
        && *skip_path == pos.path
        && pos.off <= skip_off.saturating_add(1)
    {
        return false;
    }
    let trimmed = before.strip_suffix(' ').unwrap_or(before);
    trimmed.ends_with(['.', '!', '?'])
}

fn audience_label(raw: &str) -> &'static str {
    match raw {
        "specialized" => tl!("Specialized"),
        "technical_executive" => tl!("Technical / Executive"),
        _ => tl!("General"),
    }
}

fn formality_label(raw: &str) -> &'static str {
    match raw {
        "informal" => tl!("Informal"),
        "formal" => tl!("Formal"),
        _ => tl!("Neutral"),
    }
}

fn preset_label(raw: &str) -> &'static str {
    match raw {
        "academic" => tl!("Academic"),
        "technical" => tl!("Technical"),
        "marketing" => tl!("Marketing"),
        "concise" => tl!("Concise"),
        _ => tl!("Default"),
    }
}

fn score_variant(score: f64) -> Variant {
    if score >= 80.0 {
        Variant::look(Emphasis::Solid, Tone::Good)
    } else if score >= 50.0 {
        Variant::look(Emphasis::Solid, Tone::Warn)
    } else {
        Variant::DANGER
    }
}

fn engine_badge(engine: &str) -> (&'static str, Tone) {
    if engine == "grammarcraft-cli" { (tl!("GrammarCraft"), Tone::Accent) } else { (tl!("Built-in Proofing"), Tone::Neutral) }
}

fn category_label(category: &str) -> &'static str {
    if category.eq_ignore_ascii_case("spelling") {
        tl!("Spelling")
    } else if category.eq_ignore_ascii_case("grammar") {
        tl!("Grammar")
    } else if category.eq_ignore_ascii_case("clarity") {
        tl!("Clarity")
    } else if category.eq_ignore_ascii_case("style") {
        tl!("Style")
    } else {
        tl!("Suggestion")
    }
}

fn category_tone(category: &str, severity: &str) -> Tone {
    if severity.eq_ignore_ascii_case("error") || category.eq_ignore_ascii_case("spelling") {
        Tone::Bad
    } else if severity.eq_ignore_ascii_case("warning") || category.eq_ignore_ascii_case("grammar") {
        Tone::Warn
    } else if category.eq_ignore_ascii_case("clarity") {
        Tone::Info
    } else {
        Tone::Accent
    }
}

fn format_reading_time(minutes: f64) -> String {
    if minutes <= 0.0 {
        crate::i18n::fmt(tl!("Reading time: {time}"), &[("time", tl!("0 min"))])
    } else if minutes < 1.0 {
        crate::i18n::fmt(tl!("Reading time: {time}"), &[("time", tl!("< 1 min"))])
    } else {
        let rounded = if (minutes - minutes.round()).abs() < 0.05 { format!("{:.0}", minutes.round()) } else { format!("{minutes:.1}") };
        let dur = crate::i18n::fmt(tl!("{minutes} min"), &[("minutes", &rounded)]);
        crate::i18n::fmt(tl!("Reading time: {time}"), &[("time", &dur)])
    }
}

fn count_for(counts: Option<&Value>, key: &str, issues: &[Value], cat: Option<&str>) -> u64 {
    counts.and_then(|c| c.get(key)).and_then(Value::as_u64).unwrap_or_else(|| match cat {
        None => issues.len() as u64,
        Some(cat) => {
            issues.iter().filter(|issue| issue.get("category").and_then(Value::as_str).is_some_and(|c| c.eq_ignore_ascii_case(cat))).count() as u64
        }
    })
}

fn overview_body(app: &mut WordApp, ui: &mut Ui, form: &mut SpellingForm) {
    let prefs_val = form.overview.as_ref().and_then(|o| o.get("prefs"));
    let realtime = prefs_val.and_then(|p| p.get("realtime")).and_then(Value::as_bool).unwrap_or(app.session.writing_prefs.realtime);
    let live_translate = prefs_val
        .and_then(|p| p.get("liveTranslate"))
        .and_then(Value::as_str)
        .unwrap_or(app.session.writing_prefs.live_translate.as_str())
        .to_string();

    let current_doc = app.session.document_id();
    let mut current_epoch = app.session.ime_body_epoch();
    if current_doc == form.document && live_translate != "off" && current_epoch != form.last_translated_epoch {
        let should_translate = caret_ends_sentence(app, form.skip_space_after_translate.as_ref());
        form.last_translated_epoch = current_epoch;
        form.skip_space_after_translate = None;
        if should_translate {
            match app.run("review.translateLive", json!({"apply": true})) {
                Ok(res) => {
                    if res.get("translated").and_then(Value::as_bool) == Some(true) && app.session.sel.is_collapsed() {
                        let focus = &app.session.sel.focus;
                        form.skip_space_after_translate = Some((focus.path.clone(), focus.off));
                    }
                    form.last_translated_epoch = app.session.ime_body_epoch();
                    form.refresh_overview(app);
                    current_epoch = app.session.ime_body_epoch();
                }
                Err(e) => {
                    form.overview_error = e;
                }
            }
        }
    } else if current_doc != form.document || live_translate == "off" {
        form.last_translated_epoch = current_epoch;
        form.skip_space_after_translate = None;
    }

    let now = ui.ctx().input(|i| i.time);
    if current_doc != form.document {
        form.pending_refresh_at = None;
        form.refresh_overview(app);
    } else if realtime {
        if current_epoch != form.last_body_epoch {
            form.last_body_epoch = current_epoch;
            form.pending_refresh_at = Some(now + 0.35);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(360));
        } else if let Some(deadline) = form.pending_refresh_at {
            if now >= deadline {
                form.pending_refresh_at = None;
                form.refresh_overview(app);
            } else {
                let remaining = ((deadline - now).max(0.01) * 1000.0).ceil() as u64;
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(remaining.min(360)));
            }
        }
    } else {
        form.pending_refresh_at = None;
    }

    let mut ask: Option<OverviewAsk> = None;

    Row::new().fill_width().align(RowAlign::SpaceBetween).show(ui, |ui, _| {
        Text::new(tl!("Writing Overview")).role(TypeRole::Heading).show(ui);
        if let Some(overview) = &form.overview {
            let engine = overview.get("engine").and_then(Value::as_str).unwrap_or("wordcraft-proof");
            let (engine_label, engine_tone) = engine_badge(engine);
            Badge::new(engine_label).variant(Variant::look(Emphasis::Soft, engine_tone)).show(ui);
        }
    });

    let prefs_val = form.overview.as_ref().and_then(|o| o.get("prefs"));
    let audience = prefs_val.and_then(|p| p.get("audience")).and_then(Value::as_str).unwrap_or(app.session.writing_prefs.audience.as_str());
    let formality = prefs_val.and_then(|p| p.get("formality")).and_then(Value::as_str).unwrap_or(app.session.writing_prefs.formality.as_str());
    let preset = prefs_val.and_then(|p| p.get("preset")).and_then(Value::as_str).unwrap_or(app.session.writing_prefs.preset.as_str());
    let live_translate = prefs_val
        .and_then(|p| p.get("liveTranslate"))
        .and_then(Value::as_str)
        .unwrap_or(app.session.writing_prefs.live_translate.as_str())
        .to_string();

    let filtered_count = form.overview.as_ref().and_then(|o| o.get("issues")).and_then(Value::as_array).map_or(0usize, |items| {
        items
            .iter()
            .filter(|issue| {
                let cat = issue.get("category").and_then(Value::as_str).unwrap_or("");
                form.category.matches(cat) && issue.get("suggestions").and_then(Value::as_array).is_some_and(|s| !s.is_empty())
            })
            .count()
    });

    Row::new().wrap(true).gap(Gap::Tight).show(ui, |ui, _| {
        if Button::new(tl!("Apply All")).variant(Variant::PRIMARY).enabled(filtered_count > 0).id_salt("editor_apply_all").show(ui).clicked() {
            ask = Some(OverviewAsk::ApplyAll);
        }
        if let Some(next_rt) = ToggleButton::new(tl!("Real-Time"), Bind::given(realtime)).id_salt("editor_realtime_toggle").show(ui).value().copied()
        {
            ask = Some(OverviewAsk::SetRealtime(next_rt));
        }
        if Button::new(tl!("Refresh")).id_salt("editor_refresh").show(ui).clicked() {
            ask = Some(OverviewAsk::Refresh);
        }
        if Button::new(tl!("Step-by-Step (F7)")).id_salt("editor_step_by_step").show(ui).clicked() {
            ask = Some(OverviewAsk::SwitchToStepByStep);
        }
    });

    let lt_entries = [
        Entry::new(0usize, tl!("Off").to_owned()),
        Entry::new(1usize, tl!("EN").to_owned()),
        Entry::new(2usize, tl!("PT-BR").to_owned()),
        Entry::new(3usize, tl!("ES").to_owned()),
    ];
    let lt_current = LIVE_TRANSLATE_OPTS.iter().position(|(tag, _)| *tag == live_translate).unwrap_or(0);
    let mut lt_idx = lt_current;
    let has_selection = !app.session.sel.is_collapsed();
    Row::new().wrap(true).gap(Gap::Tight).show(ui, |ui, _| {
        Text::new(tl!("Live Translate:")).shade(Shade::Muted).show(ui);
        Segmented::new(tl!("Live Translate"), Bind::bound(&mut lt_idx), &lt_entries).show(ui);
        if Button::new(tl!("Translate Selection"))
            .enabled(live_translate != "off" && has_selection)
            .id_salt("editor_translate_selection")
            .show(ui)
            .clicked()
        {
            ask = Some(OverviewAsk::TranslateSelection);
        }
    });
    if lt_idx != lt_current
        && let Some((tag, _)) = LIVE_TRANSLATE_OPTS.get(lt_idx)
    {
        ask = Some(OverviewAsk::SetLiveTranslate((*tag).to_string()));
    }

    Row::new().wrap(true).gap(Gap::Tight).show(ui, |ui, _| {
        if let Some(lang) = form.overview.as_ref().and_then(|o| o.get("language")).and_then(Value::as_str).filter(|s| !s.is_empty()) {
            Badge::new(lang.to_owned()).variant(Variant::look(Emphasis::Outline, Tone::Neutral)).show(ui);
        }
        Badge::new(crate::i18n::fmt(tl!("Audience: {value}"), &[("value", audience_label(audience))]))
            .variant(Variant::look(Emphasis::Soft, Tone::Neutral))
            .show(ui);
        Badge::new(crate::i18n::fmt(tl!("Formality: {value}"), &[("value", formality_label(formality))]))
            .variant(Variant::look(Emphasis::Soft, Tone::Neutral))
            .show(ui);
        if preset != "default" {
            Badge::new(crate::i18n::fmt(tl!("Preset: {value}"), &[("value", preset_label(preset))]))
                .variant(Variant::look(Emphasis::Soft, Tone::Info))
                .show(ui);
        }
        if live_translate != "off" {
            Badge::new(crate::i18n::fmt(tl!("Live Translate: {lang}"), &[("lang", live_translate_label(&live_translate))]))
                .variant(Variant::look(Emphasis::Soft, Tone::Accent))
                .show(ui);
        }
        if let Some(sg) = prefs_val.and_then(|p| p.get("styleGuide")).filter(|v| v.is_object()) {
            let sg_name = sg.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(tl!("Custom"));
            let sg_count = sg.get("ruleCount").and_then(Value::as_u64).unwrap_or(0);
            Badge::new(crate::i18n::fmt(tl!("Style Guide: {name} ({count})"), &[("name", sg_name), ("count", &sg_count.to_string())]))
                .variant(Variant::look(Emphasis::Soft, Tone::Accent))
                .show(ui);
        }
    });

    if !form.overview_error.is_empty() {
        Notice::new(Tone::Bad, form.overview_error.clone()).show(ui);
    }
    if !realtime && (form.document != app.session.document_id() || form.epoch != app.session.ime_body_epoch()) {
        Notice::new(Tone::Info, tl!("The document changed. Refresh to update findings.")).show(ui);
    }

    if let Some(overview) = form.overview.clone() {
        let score = overview.get("score").and_then(Value::as_f64).unwrap_or(100.0).clamp(0.0, 100.0);
        let score_int = score.round() as u32;
        let score_text = crate::i18n::fmt(tl!("{score} / 100"), &[("score", &score_int.to_string())]);
        let flesch = overview.get("fleschEase").and_then(Value::as_f64).unwrap_or(0.0);
        let flesch_str = format!("{flesch:.1}");
        let flesch_text = crate::i18n::fmt(tl!("Reading ease: {value}"), &[("value", &flesch_str)]);
        let minutes = overview.get("readingMinutes").and_then(Value::as_f64).unwrap_or(0.0).max(0.0);
        let time_text = format_reading_time(minutes);
        let tone_val = overview.get("tone").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("—");
        let tone_text = crate::i18n::fmt(tl!("Tone: {tone}"), &[("tone", tone_val)]);

        Stack::new().surface(SurfaceKind::Frame).pad(Pad::Regular).gap(Gap::Tight).fill_width().id_salt("editor_summary_card").show(ui, |ui, _| {
            Row::new().fill_width().align(RowAlign::SpaceBetween).show(ui, |ui, _| {
                Text::new(tl!("Writing Score")).role(TypeRole::BodyStrong).show(ui);
                Text::new(score_text.clone()).role(TypeRole::BodyStrong).numeric(f64::from(score_int)).show(ui);
            });
            Progress::new((score / 100.0) as f32).label(tl!("Writing Score")).variant(score_variant(score)).sizing(Sizing::FillWidth).show(ui);
            Row::new().wrap(true).gap(Gap::Item).show(ui, |ui, _| {
                Text::new(flesch_text.clone()).shade(Shade::Muted).show(ui);
                Text::new(time_text.clone()).shade(Shade::Muted).show(ui);
                Text::new(tone_text.clone()).shade(Shade::Muted).show(ui);
            });
        });

        Divider::horizontal().show(ui);

        let issues = overview.get("issues").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        let counts = overview.get("counts");
        let total = count_for(counts, "total", issues, None);
        let spelling_n = count_for(counts, "spelling", issues, Some("spelling"));
        let grammar_n = count_for(counts, "grammar", issues, Some("grammar"));
        let clarity_n = count_for(counts, "clarity", issues, Some("clarity"));
        let style_n = count_for(counts, "style", issues, Some("style"));

        let entries = [
            Entry::new(IssueCategory::All.index(), crate::i18n::fmt(tl!("All ({count})"), &[("count", &total.to_string())])),
            Entry::new(IssueCategory::Spelling.index(), crate::i18n::fmt(tl!("Spelling ({count})"), &[("count", &spelling_n.to_string())])),
            Entry::new(IssueCategory::Grammar.index(), crate::i18n::fmt(tl!("Grammar ({count})"), &[("count", &grammar_n.to_string())])),
            Entry::new(IssueCategory::Clarity.index(), crate::i18n::fmt(tl!("Clarity ({count})"), &[("count", &clarity_n.to_string())])),
            Entry::new(IssueCategory::Style.index(), crate::i18n::fmt(tl!("Style ({count})"), &[("count", &style_n.to_string())])),
        ];
        let mut cat_idx = form.category.index();
        Segmented::new(tl!("Category"), Bind::bound(&mut cat_idx), &entries).show(ui);
        form.category = IssueCategory::from_index(cat_idx);

        if issues.is_empty() {
            Notice::new(Tone::Good, tl!("No writing issues found.")).show(ui);
        } else {
            let mut shown_any = false;
            for (idx, issue) in issues.iter().enumerate() {
                let category = issue.get("category").and_then(Value::as_str).unwrap_or("");
                if !form.category.matches(category) {
                    continue;
                }
                shown_any = true;
                let severity = issue.get("severity").and_then(Value::as_str).unwrap_or("");
                let title = issue.get("title").and_then(Value::as_str).unwrap_or("");
                let explanation = issue.get("explanation").and_then(Value::as_str).unwrap_or("");
                let matched = issue.get("text").and_then(Value::as_str).unwrap_or("");
                let suggestions: Vec<String> =
                    issue.get("suggestions").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
                let start = issue.get("start").cloned().unwrap_or(Value::Null);
                let end = issue.get("end").cloned().unwrap_or(Value::Null);
                let has_range = start.is_object() && end.is_object();
                let tone = category_tone(category, severity);

                Stack::new().surface(SurfaceKind::Frame).pad(Pad::Regular).gap(Gap::Tight).fill_width().id_salt(("editor_issue", idx)).show(
                    ui,
                    |ui, _| {
                        Row::new().fill_width().align(RowAlign::SpaceBetween).show(ui, |ui, _| {
                            Badge::new(category_label(category)).variant(Variant::look(Emphasis::Soft, tone)).show(ui);
                            let mut jump = Button::new(tl!("Jump")).enabled(has_range).id_salt(("editor_jump", idx));
                            if !matched.is_empty() {
                                jump = jump.tooltip(crate::i18n::fmt(tl!("Jump to {text}"), &[("text", matched)]));
                            }
                            if jump.show(ui).clicked() {
                                ask = Some(OverviewAsk::Jump { start: start.clone(), end: end.clone() });
                            }
                        });
                        if !title.is_empty() {
                            Text::new(title.to_owned()).role(TypeRole::BodyStrong).show(ui);
                        }
                        if !explanation.is_empty() {
                            Text::new(explanation.to_owned()).shade(Shade::Muted).show(ui);
                        }
                        if !matched.is_empty() {
                            Text::styled(vec![Span::new(matched.to_owned()).flag(tone)]).show(ui);
                        }
                        if !suggestions.is_empty() {
                            Row::new().wrap(true).gap(Gap::Tight).show(ui, |ui, _| {
                                for (s_idx, suggestion) in suggestions.iter().enumerate() {
                                    let label = if suggestion.is_empty() { tl!("Remove").to_owned() } else { suggestion.clone() };
                                    if Button::new(label)
                                        .variant(Variant::look(Emphasis::Outline, Tone::Accent))
                                        .enabled(has_range)
                                        .id_salt(("editor_fix", idx, s_idx))
                                        .show(ui)
                                        .clicked()
                                    {
                                        ask = Some(OverviewAsk::ApplyFix { start: start.clone(), end: end.clone(), replacement: suggestion.clone() });
                                    }
                                }
                            });
                        }
                    },
                );
            }
            if !shown_any {
                Notice::new(Tone::Neutral, tl!("No issues in this category.")).show(ui);
            }
        }
    }

    let ctx = ui.ctx().clone();
    let Some(ask) = ask else { return };
    match ask {
        OverviewAsk::Refresh => form.refresh_overview(app),
        OverviewAsk::SwitchToStepByStep => match app.execute("review.spelling", json!({})) {
            Ok(issue) => *form = SpellingForm::new(app, issue),
            Err(e) => form.overview_error = e,
        },
        OverviewAsk::ApplyAll => match app.run("review.applyAllEditorFixes", json!({"category": form.category.as_str()})) {
            Ok(res) => {
                if let Some(overview) = res.get("overview").filter(|o| o.is_object()) {
                    form.apply_overview_payload(app, overview.clone());
                } else {
                    form.refresh_overview(app);
                }
            }
            Err(e) => form.overview_error = e,
        },
        OverviewAsk::SetRealtime(next_rt) => match app.run("review.writingPrefs", json!({"realtime": next_rt})) {
            Ok(_) => form.refresh_overview(app),
            Err(e) => form.overview_error = e,
        },
        OverviewAsk::SetLiveTranslate(target) => match app.run("review.writingPrefs", json!({"liveTranslate": target})) {
            Ok(_) => {
                form.sync_translated_epoch(app);
                form.refresh_overview(app);
            }
            Err(e) => form.overview_error = e,
        },
        OverviewAsk::TranslateSelection => match app.run("review.translateSelection", json!({})) {
            Ok(_) => {
                form.sync_translated_epoch(app);
                form.refresh_overview(app);
            }
            Err(e) => form.overview_error = e,
        },
        OverviewAsk::Jump { start, end } => {
            let _ = app.run("select.range", json!({"anchor": start, "focus": end}));
            app.canvas.focus_page(&ctx);
        }
        OverviewAsk::ApplyFix { start, end, replacement } => {
            match app.run("review.applyEditorFix", json!({"start": start, "end": end, "replacement": replacement})) {
                Ok(_) => form.refresh_overview(app),
                Err(e) => form.overview_error = e,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable;
    use wordcraft_doc::{Document, Pos, StoryRef};
    use wordcraft_engine::Session;

    use super::*;
    use crate::Services;

    fn app(text: &str) -> WordApp {
        WordApp::new(Session::new(Document::from_text(text)), Services::default())
    }

    fn frame(ui: &mut Ui, app: &mut WordApp) {
        let ctx = ui.ctx().clone();
        app.logic(&ctx);
        app.ui(ui);
    }

    fn harness(text: &str) -> egui_kittest::Harness<'static, WordApp> {
        let mut app = app(text);
        app.run("review.spelling", json!({})).unwrap();
        let mut h = crate::test_harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(frame, app);
        h.run_steps(6);
        h
    }

    fn form(app: &WordApp) -> &SpellingForm {
        app.spelling_review.as_ref().expect("proofing pane expected")
    }

    #[test]
    fn spelling_review_dialog_changes_a_suggestion_and_undo_restores_the_word() {
        let mut h = harness("The quick brwn fox.");
        assert!(!h.state().canvas.context_menu_open);
        let replacement = form(h.state()).issue["suggestions"][0].as_str().unwrap().to_string();
        h.get_by_label(&replacement).click();
        h.run_steps(3);
        assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), format!("The quick {replacement} fox."));
        assert!(form(h.state()).done());
        h.get_by_label("Close").click();
        h.run_steps(2);
        assert!(h.state().spelling_review.is_none());
        h.state_mut().run("edit.undo", json!({})).unwrap();
        assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), "The quick brwn fox.");
    }

    #[test]
    fn spelling_review_dialog_ignore_once_advances_and_finishes_without_changing_text() {
        let text = "The brwn fox and brwn dog.";
        let mut h = harness(text);
        let first = h.state().session.sel.clone();
        h.get_by_label("Ignore Once").click();
        h.run_steps(3);
        assert_ne!(h.state().session.sel, first);
        assert_eq!(form(h.state()).issue["text"], "brwn");
        h.get_by_label("Ignore Once").click();
        h.run_steps(3);
        assert!(form(h.state()).done());
        assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), text);
        h.get_by_label("Check Again").click();
        h.run_steps(3);
        assert_eq!(h.state().session.sel, first, "Ignore Once never adds a word to the dictionary");
    }

    #[test]
    fn spelling_review_dialog_ignore_all_and_add_to_dictionary_advance() {
        for (word, button) in [("zqproofingdialogignore", "Ignore All"), ("zqproofingdialogcustom", "Add to Dictionary")] {
            let text = format!("The {word} fox and {word} dog.");
            let mut h = harness(&text);
            h.get_by_label(button).click();
            h.run_steps(3);
            assert!(form(h.state()).done());
            assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), text);
            assert!(h.state_mut().session.run("review.issues", &json!({})).unwrap().as_array().unwrap().is_empty());
        }
    }

    #[test]
    fn spelling_review_dialog_selected_spelling_stays_actionable_when_grammar_overlaps() {
        let mut a = app("A sentense sentense.");
        a.session.sel = Selection::caret(Pos::body(0, 11));
        a.run("review.spelling", json!({"wrap": false})).unwrap();
        let mut f = a.spelling_review.take().unwrap();
        assert_eq!(f.issue["kind"], "spelling");
        assert!(f.current(&mut a), "the selected typo is current despite overlapping grammar");
        f.replacement = "sentence".into();
        f.act(&mut a, Some("review.applySuggestion"));
        assert!(f.message.is_empty());
        assert_eq!(a.session.doc.plain_text(StoryRef::Body), "A sentense sentence.");
        a.run("edit.undo", json!({})).unwrap();
        assert_eq!(a.session.doc.plain_text(StoryRef::Body), "A sentense sentense.");
    }

    #[test]
    fn spelling_review_dialog_refuses_a_stale_selection_or_replaced_body() {
        for replace in [false, true] {
            let mut a = app("The brwn fox and brwn dog.");
            let issue = a.execute("review.spelling", json!({})).unwrap();
            assert!(a.dialog_host.is_empty() && a.spelling_review.is_none(), "programmatic calls never open a pane or window");
            let mut f = SpellingForm::new(&a, issue);
            f.replacement = "brown".into();
            if replace {
                a.execute("document.setText", json!({"text": "The brwn fox and brwn dog."})).unwrap();
            } else {
                a.session.sel = Selection::caret(Pos::body(0, 0));
            }
            let before = a.session.doc.plain_text(StoryRef::Body);
            f.act(&mut a, Some("review.applySuggestion"));
            assert!(!f.message.is_empty());
            assert_eq!(a.session.doc.plain_text(StoryRef::Body), before);
        }
    }

    #[test]
    fn spelling_review_dialog_shows_completion_without_issues_and_close_returns_to_document() {
        let mut h = harness("The quick brown fox.");
        assert!(form(h.state()).done());
        // A notice is named by its text on more than one node (the notice and its message), so ask for any.
        let notice = egui_kittest::kittest::By::new().label("The spelling and grammar check is complete.");
        assert!(h.query_all(notice).next().is_some(), "the completion notice shows");
        h.get_by_label("Close").click();
        h.run_steps(2);
        assert!(h.state().spelling_review.is_none());
    }

    #[test]
    fn spelling_review_dialog_pane_is_local_to_each_window_and_clears_on_document_switch() {
        let mut a = app("The brwn fox.");
        a.run("review.spelling", json!({})).unwrap();
        let mut other = crate::window_ui::WindowUi::new(a.session.document_id());
        a.swap_window(&mut other);
        assert!(a.spelling_review.is_none());
        a.swap_window(&mut other);
        assert_eq!(form(&a).issue["text"], "brwn");
        a.run("file.new", json!({})).unwrap();
        assert!(a.spelling_review.is_none());
    }

    fn editor_harness(text: &str) -> egui_kittest::Harness<'static, WordApp> {
        let mut app = app(text);
        app.run("review.editor", json!({})).unwrap();
        let mut h = crate::test_harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(frame, app);
        h.run_steps(6);
        h
    }

    #[test]
    fn editor_overview_mode_toggles_with_step_by_step_and_filters_categories() {
        let style_json = serde_json::to_string(&json!({
            "version": 1,
            "name": "House Guide",
            "rules": [{
                "id": "use-use",
                "kind": "preferred_term",
                "pattern": "utilize",
                "replacement": "use",
                "message": "Prefer simple wording."
            }]
        }))
        .unwrap();

        let mut app = app("The the brwn fox can utilize clarity.");
        app.run("review.importStyleGuide", json!({"json": style_json})).unwrap();
        app.run("review.editor", json!({})).unwrap();
        let mut h = crate::test_harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(frame, app);
        h.run_steps(6);

        assert!(form(h.state()).is_overview(), "review.editor opens Overview mode");
        assert!(form(h.state()).overview.is_some());
        assert!(h.query_all(egui_kittest::kittest::By::new().label("Writing Overview")).next().is_some());
        assert!(h.query_all(egui_kittest::kittest::By::new().label("Writing Score")).next().is_some());

        // Filter through Spelling, Grammar, Clarity, Style, and All.
        h.get(egui_kittest::kittest::By::new().label_contains("Spelling (")).click();
        h.run_steps(2);
        assert_eq!(form(h.state()).category, IssueCategory::Spelling);

        h.get(egui_kittest::kittest::By::new().label_contains("Grammar (")).click();
        h.run_steps(2);
        assert_eq!(form(h.state()).category, IssueCategory::Grammar);

        h.get(egui_kittest::kittest::By::new().label_contains("Style (")).click();
        h.run_steps(2);
        assert_eq!(form(h.state()).category, IssueCategory::Style);
        assert!(h.query_all(egui_kittest::kittest::By::new().label("Style: \"utilize\"")).next().is_some());

        h.get(egui_kittest::kittest::By::new().label_contains("Clarity (")).click();
        h.run_steps(2);
        assert_eq!(form(h.state()).category, IssueCategory::Clarity);
        if form(h.state()).overview.as_ref().and_then(|o| o["counts"]["clarity"].as_u64()).unwrap_or(0) == 0 {
            assert!(h.query_all(egui_kittest::kittest::By::new().label("No issues in this category.")).next().is_some());
        }

        h.get(egui_kittest::kittest::By::new().label_contains("All (")).click();
        h.run_steps(2);
        assert_eq!(form(h.state()).category, IssueCategory::All);

        // Toggle Step-by-Step (F7) and back to Writing Overview.
        h.get_by_label("Step-by-Step (F7)").click();
        h.run_steps(3);
        assert!(!form(h.state()).is_overview());
        h.get_by_label("Writing Overview").click();
        h.run_steps(3);
        assert!(form(h.state()).is_overview());
    }

    #[test]
    fn editor_overview_one_click_fix_and_apply_all_update_document_and_findings() {
        let mut h = editor_harness("The brwn fox.");
        let suggestion = form(h.state()).overview.as_ref().unwrap()["issues"][0]["suggestions"][0].as_str().unwrap().to_string();
        h.get_by_label(&suggestion).click();
        h.run_steps(4);
        assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), format!("The {suggestion} fox."));
        assert_eq!(form(h.state()).overview.as_ref().unwrap()["counts"]["total"].as_u64(), Some(0));
        assert!(h.query_all(egui_kittest::kittest::By::new().label("No writing issues found.")).next().is_some());

        // Multi-issue Apply All across spelling + style guide rules.
        let style_json = serde_json::to_string(&json!({
            "version": 1,
            "name": "Fix Guide",
            "rules": [{
                "id": "use-use",
                "kind": "preferred_term",
                "pattern": "utilize",
                "replacement": "use",
                "message": "Prefer use."
            }]
        }))
        .unwrap();
        let mut app2 = app("The brwn fox should utilize care.");
        app2.run("review.importStyleGuide", json!({"json": style_json})).unwrap();
        app2.run("review.editor", json!({})).unwrap();
        let mut h2 = crate::test_harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(frame, app2);
        h2.run_steps(6);

        let initial_total = form(h2.state()).overview.as_ref().unwrap()["counts"]["total"].as_u64().unwrap_or(0);
        assert!(initial_total >= 2, "expected both spelling and style findings, got {initial_total}");
        h2.get_by_label("Apply All").click();
        h2.run_steps(4);
        let body_after = h2.state().session.doc.plain_text(StoryRef::Body);
        assert!(!body_after.contains("brwn") && !body_after.contains("utilize"), "Apply All fixed both issues: {body_after:?}");
        assert_eq!(form(h2.state()).overview.as_ref().unwrap()["counts"]["total"].as_u64(), Some(0));
    }

    #[test]
    fn editor_overview_writing_prefs_and_style_guide_badge_update_live() {
        let mut h = editor_harness("The quick fox.");

        // Toggle Real-Time off via UI button -> subsequent edit shows manual refresh notice instead of auto-refreshing.
        h.get_by_label("Real-Time").click();
        h.run_steps(3);
        assert!(!h.state().session.writing_prefs.realtime);
        h.state_mut().execute("document.setText", json!({"text": "The brwn fox."})).unwrap();
        h.run_steps(3);
        assert!(
            h.query_all(egui_kittest::kittest::By::new().label("The document changed. Refresh to update findings.")).next().is_some(),
            "stale notice appears when Real-Time is off"
        );

        // Update goals and import a Style Guide, then Refresh to verify live badges.
        h.state_mut().run("review.writingPrefs", json!({"audience": "specialized", "formality": "formal", "preset": "academic"})).unwrap();
        let style_json = serde_json::to_string(&json!({
            "version": 1,
            "name": "Acme Editorial",
            "rules": [{
                "id": "no-utilize",
                "kind": "preferred_term",
                "pattern": "utilize",
                "replacement": "use",
                "message": "Prefer use."
            }]
        }))
        .unwrap();
        h.state_mut().run("review.importStyleGuide", json!({"json": style_json})).unwrap();
        h.get_by_label("Refresh").click();
        h.run_steps(4);

        assert!(h.query_all(egui_kittest::kittest::By::new().label("Audience: Specialized")).next().is_some());
        assert!(h.query_all(egui_kittest::kittest::By::new().label("Formality: Formal")).next().is_some());
        assert!(h.query_all(egui_kittest::kittest::By::new().label("Preset: Academic")).next().is_some());
        assert!(h.query_all(egui_kittest::kittest::By::new().label("Style Guide: Acme Editorial (1)")).next().is_some());

        h.state_mut().run("review.clearStyleGuide", json!({})).unwrap();
        h.get_by_label("Refresh").click();
        h.run_steps(3);
        assert!(h.query_all(egui_kittest::kittest::By::new().label_contains("Style Guide:")).next().is_none());
    }

    #[test]
    fn editor_overview_live_translate_selector_and_anti_loop_epoch_guard() {
        let mut h = editor_harness("");

        for label in ["Off", "EN", "PT-BR", "ES"] {
            assert!(h.query_all(egui_kittest::kittest::By::new().label(label)).next().is_some(), "missing Live Translate segment {label}");
        }

        h.get_by_label("PT-BR").click();
        h.run_steps(3);
        assert_eq!(h.state().session.writing_prefs.live_translate, "pt-BR");
        assert!(h.query_all(egui_kittest::kittest::By::new().label("Live Translate: PT-BR")).next().is_some());

        // Completing a sentence with a known phrase triggers one-shot translation and syncs epoch.
        h.state_mut().execute("document.setText", json!({"text": "Good morning."})).unwrap();
        h.state_mut().session.sel = Selection::caret(Pos::body(0, "Good morning.".len()));
        h.run_steps(4);
        assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), "Bom dia.");
        let translated_epoch = h.state().session.ime_body_epoch();
        assert_eq!(form(h.state()).last_translated_epoch, translated_epoch);
        assert!(form(h.state()).skip_space_after_translate.is_some());

        // Subsequent frames without edits must not re-translate or loop.
        h.run_steps(6);
        assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), "Bom dia.");
        assert_eq!(h.state().session.ime_body_epoch(), translated_epoch);

        // Typing the first space right after translation is suppressed by `skip_space_after_translate`.
        h.state_mut().run("text.insert", json!({"text": " "})).unwrap();
        assert!(!caret_ends_sentence(h.state(), form(h.state()).skip_space_after_translate.as_ref()));
        h.run_steps(4);
        assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), "Bom dia. ");
        assert_eq!(form(h.state()).last_translated_epoch, h.state().session.ime_body_epoch());
    }
}
