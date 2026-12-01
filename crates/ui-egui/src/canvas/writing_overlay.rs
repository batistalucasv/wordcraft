//! Per-category writing underlines and floating inline suggestion cards over the document canvas.

use std::time::Duration;

use craft::behavior::Metrics;
use craft::behavior::kurbo::Point;
use craft::behavior::overlay::MinWidth;
use craft::pages::ui::{PageBody, PlacedPage};
use craft::theme::variant::Tone;
use craft::theme::{Emphasis, Variant};
use craft::ui::buttons::Button;
use craft::ui::contract::overlay::{Anchor, Dismiss, Outside};
use craft::ui::contract::{
    Access, Bind, Common, Component, Cx, Gap, MeasureCx, Pad, PaintUi, Props as _, Role, RowAlign, Show as _, ShowContainer as _, WrapWidth,
};
use craft::ui::display::{Badge, Shade, Text};
use craft::ui::layout_components::{Row, Stack};
use craft::ui::popover::Popover;
use craft::ui::primitives::{Dashes, DataWidth, PaintShape};
use craft::ui::runtime::env::Label;
use craft::ui::runtime::focus::Initial;
use craft::ui::style::{ComponentStyle, DataColor, StyleCx, SurfaceKind, TypeRole};
use egui::{Color32, Pos2, Rect, Response, Ui, pos2};
use serde_json::{Value, json};
use wordcraft_doc::{Pos, StoryRef};
use wordcraft_layout::{DocLayout, Placed};

use crate::WordApp;

const MAX_CANVAS_ISSUES: usize = 500;

#[derive(Clone, Copy)]
enum UnderlineKind {
    Wave,
    Double,
    Dashed,
    Dotted,
}

struct UnderlineMark {
    p0: Pos2,
    p1: Pos2,
    color: Color32,
    style: UnderlineKind,
    width: f32,
    scale: f32,
}

struct ParsedIssue {
    idx: usize,
    category: String,
    rule_id: String,
    title: String,
    explanation: String,
    suggestions: Vec<String>,
    start_val: Value,
    end_val: Value,
    start: Pos,
    end: Pos,
}

struct IssueSpan {
    issue_idx: usize,
    hit_rect: Rect,
}

#[derive(Clone, Debug, PartialEq, ComponentStyle)]
struct WritingUnderlinesStyle {
    #[style(metrics)]
    metrics: Metrics,
}

#[derive(craft::ui::contract::Component, craft::ui::contract::Props)]
#[component(canvas_control)]
struct WritingUnderlines<'a> {
    #[common]
    common: Common,
    marks: &'a [UnderlineMark],
}

impl<'a> WritingUnderlines<'a> {
    fn new(label: impl Into<Label>, marks: &'a [UnderlineMark]) -> Self {
        WritingUnderlines { common: Common::new(), marks }.label(label)
    }
}

impl Component for WritingUnderlines<'_> {
    const ROLE: Role = Role::GRAPHICS_OBJECT;
    const ALT_ROLES: &'static [Role] = &[Role::None];
    const INPUT: craft::behavior::Input = craft::behavior::Input::Display;
    const PARTS: bool = false;
    const STOPS: bool = false;
    const OVERLAYS: bool = false;
    type Style = WritingUnderlinesStyle;
    type Output = Response;

    fn style(_: &StyleCx<'_>, _: WritingUnderlinesStyleKey) -> WritingUnderlinesStyle {
        WritingUnderlinesStyle { metrics: Metrics::new() }
    }

    fn measure(&mut self, _: &MeasureCx<'_, Self>) -> egui::Vec2 {
        egui::Vec2::ZERO
    }

    fn paint(&mut self, ui: &mut PaintUi<'_>, _cx: &Cx<'_, Self>) {
        let draw = ui.draw();
        for mark in self.marks {
            let color = DataColor::new(mark.color);
            let width = DataWidth::points(mark.width);
            match mark.style {
                UnderlineKind::Wave => {
                    let pts = wave_points(mark.p0, mark.p1, mark.scale);
                    if pts.len() >= 2 {
                        draw.stroke(&PaintShape::Path(pts), width, color);
                    }
                }
                UnderlineKind::Double => {
                    let offset = (1.6 * mark.scale).max(1.5);
                    draw.stroke(&PaintShape::Path(vec![mark.p0, mark.p1]), width, color);
                    draw.stroke(&PaintShape::Path(vec![pos2(mark.p0.x, mark.p0.y + offset), pos2(mark.p1.x, mark.p1.y + offset)]), width, color);
                }
                UnderlineKind::Dashed => {
                    let dash = (4.0 * mark.scale).max(3.0);
                    let gap = (2.5 * mark.scale).max(2.0);
                    draw.dashed(&[mark.p0, mark.p1], Dashes::new(dash, gap), width, color);
                }
                UnderlineKind::Dotted => {
                    let dot = (1.5 * mark.scale).max(1.2);
                    let gap = (2.5 * mark.scale).max(2.0);
                    draw.dashed(&[mark.p0, mark.p1], Dashes::new(dot, gap), width, color);
                }
            }
        }
    }

    fn access(&self, access: &mut Access, _: &Cx<'_, Self>) {
        access.role(Role::None);
    }

    fn finish(self, cx: Cx<'_, Self>) -> Response {
        cx.response.clone()
    }
}

fn wave_points(p0: Pos2, p1: Pos2, scale: f32) -> Vec<Pos2> {
    let span = p1.x - p0.x;
    if span < 1.0 {
        return Vec::new();
    }
    let step = (2.5 * scale).max(2.0);
    let amp = (1.0 * scale).max(0.8);
    let count = ((span / step).ceil() as usize).clamp(2, 512);
    let mut pts = Vec::with_capacity(count + 1);
    for i in 0..=count {
        let t = i as f32 / count as f32;
        let x = p0.x + span * t;
        let y = if i % 2 == 0 { p0.y - amp * 0.5 } else { p0.y + amp * 0.5 };
        pts.push(pos2(x, y));
    }
    pts
}

fn is_tone_issue(category: &str, rule_id: &str) -> bool {
    category.eq_ignore_ascii_case("tone") || (category.eq_ignore_ascii_case("style") && rule_id.to_ascii_lowercase().contains("tone"))
}

fn category_visual(category: &str, rule_id: &str) -> (Color32, UnderlineKind, &'static str, Tone) {
    if is_tone_issue(category, rule_id) {
        (Color32::from_rgb(0xE6, 0x77, 0x00), UnderlineKind::Dotted, tl!("Tone"), Tone::Warn)
    } else if category.eq_ignore_ascii_case("clarity") {
        (Color32::from_rgb(0x69, 0x65, 0xDB), UnderlineKind::Dashed, tl!("Clarity"), Tone::Info)
    } else if category.eq_ignore_ascii_case("style") {
        (Color32::from_rgb(0x0C, 0xA6, 0x78), UnderlineKind::Dotted, tl!("Style"), Tone::Accent)
    } else if category.eq_ignore_ascii_case("grammar") {
        (Color32::from_rgb(0x2B, 0x57, 0xC0), UnderlineKind::Double, tl!("Grammar"), Tone::Warn)
    } else if category.eq_ignore_ascii_case("spelling") {
        (Color32::from_rgb(0xE0, 0x24, 0x24), UnderlineKind::Wave, tl!("Spelling"), Tone::Bad)
    } else {
        (Color32::from_rgb(0x0C, 0xA6, 0x78), UnderlineKind::Dotted, tl!("Suggestion"), Tone::Accent)
    }
}

fn parse_overview_issues(overview: &Value) -> Vec<ParsedIssue> {
    let Some(arr) = overview.get("issues").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (idx, item) in arr.iter().take(MAX_CANVAS_ISSUES).enumerate() {
        let start_val = item.get("start").cloned().unwrap_or(Value::Null);
        let end_val = item.get("end").cloned().unwrap_or(Value::Null);
        let Ok(start) = serde_json::from_value::<Pos>(start_val.clone()) else { continue };
        let Ok(end) = serde_json::from_value::<Pos>(end_val.clone()) else { continue };
        if start.story != StoryRef::Body || end.story != StoryRef::Body || start >= end {
            continue;
        }
        let suggestions =
            item.get("suggestions").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
        out.push(ParsedIssue {
            idx,
            category: item.get("category").and_then(Value::as_str).unwrap_or("").to_string(),
            rule_id: item.get("ruleId").and_then(Value::as_str).unwrap_or("").to_string(),
            title: item.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
            explanation: item.get("explanation").and_then(Value::as_str).unwrap_or("").to_string(),
            suggestions,
            start_val,
            end_val,
            start,
            end,
        });
    }
    out
}

fn collect_placed_items(items: &[Placed], placed: &PlacedPage, issues: &[ParsedIssue], marks: &mut Vec<UnderlineMark>, spans: &mut Vec<IssueSpan>) {
    for item in items {
        match item {
            Placed::Lines { story: StoryRef::Body, path, para, l0, l1, x, y, turn } if !turn.is_turned() => {
                let Some(first) = para.lines.get(*l0) else { continue };
                for issue in issues {
                    if issue.start.path > *path || issue.end.path < *path {
                        continue;
                    }
                    let start_off = if issue.start.path == *path { issue.start.off } else { 0 };
                    let end_off = if issue.end.path == *path { issue.end.off } else { usize::MAX };
                    if start_off >= end_off {
                        continue;
                    }
                    let is_spelling = issue.category.eq_ignore_ascii_case("spelling");
                    let is_grammar = issue.category.eq_ignore_ascii_case("grammar");
                    let already_drawn =
                        (is_spelling || is_grammar) && para.issues.iter().any(|(s, e, g)| *g == is_grammar && *s == start_off && *e == end_off);
                    let (color, style, _, _) = category_visual(&issue.category, &issue.rule_id);
                    let scale = placed.scale as f32;

                    for li in *l0..*l1 {
                        let Some(line) = para.lines.get(li) else { continue };
                        if end_off <= line.start || start_off >= line.stop {
                            continue;
                        }
                        let top = *y + (line.top - first.top);
                        let base = top + (line.baseline - line.top);
                        let bottom = top + line.height;
                        let underline_y = base + 2.5;
                        let limit = para.caret_limit(li);
                        for (x0, x1) in para.x_spans(li, start_off.max(line.start), end_off.min(line.stop)) {
                            let (x0, x1) = limit.map_or((x0, x1), |m| (x0.min(m), x1.min(m)));
                            if x1 - x0 < 1.0 {
                                continue;
                            }
                            let p0 = placed.to_screen(Point::new(f64::from(*x + x0), f64::from(underline_y)));
                            let p1 = placed.to_screen(Point::new(f64::from(*x + x1), f64::from(underline_y)));
                            let tl = placed.to_screen(Point::new(f64::from(*x + x0), f64::from(top)));
                            let br = placed.to_screen(Point::new(f64::from(*x + x1), f64::from(bottom)));
                            let hit_rect = Rect::from_two_pos(tl, br).expand2(egui::vec2(0.0, 3.0));
                            spans.push(IssueSpan { issue_idx: issue.idx, hit_rect });
                            if !already_drawn {
                                marks.push(UnderlineMark { p0, p1, color, style, width: (0.95 * scale).max(0.85), scale });
                            }
                        }
                    }
                }
            }
            Placed::Clip { items, .. } => collect_placed_items(items, placed, issues, marks, spans),
            _ => {}
        }
    }
}

fn collect_underlines(layout: &DocLayout, pages: &[PlacedPage], issues: &[ParsedIssue]) -> (Vec<UnderlineMark>, Vec<IssueSpan>) {
    let mut marks = Vec::new();
    let mut spans = Vec::new();
    for placed in pages {
        let Some(page) = layout.pages.get(placed.page) else { continue };
        collect_placed_items(&page.items, placed, issues, &mut marks, &mut spans);
    }
    (marks, spans)
}

fn maybe_refresh_cached_overview(app: &mut WordApp, ui: &Ui) {
    let doc_id = app.session.document_id();
    let epoch = app.session.ime_body_epoch();
    let Some((cached_doc, cached_epoch, _)) = &app.canvas.editor_overview else {
        return;
    };
    if *cached_doc != doc_id {
        app.canvas.editor_overview = None;
        app.canvas.editor_overview_due = None;
        app.canvas.editor_active_card = None;
        return;
    }
    if !app.session.writing_prefs.realtime || *cached_epoch == epoch || app.spelling_review.as_ref().is_some_and(|f| f.is_overview()) {
        return;
    }
    let now = ui.ctx().input(|i| i.time);
    match app.canvas.editor_overview_due {
        Some((due_epoch, deadline)) if due_epoch == epoch => {
            if now >= deadline {
                app.canvas.editor_overview_due = None;
                if let Ok(ov) = app.execute("review.editorOverview", json!({})) {
                    app.update_cached_overview(ov);
                }
            } else {
                let remaining = ((deadline - now).max(0.01) * 1000.0).ceil() as u64;
                ui.ctx().request_repaint_after(Duration::from_millis(remaining.min(360)));
            }
        }
        _ => {
            app.canvas.editor_overview_due = Some((epoch, now + 0.35));
            ui.ctx().request_repaint_after(Duration::from_millis(360));
        }
    }
}

/// Draws per-category underlines over visible pages from cached `review.editorOverview` findings.
pub(super) fn show_underlines(app: &mut WordApp, ui: &mut Ui, layout: &DocLayout, body: &PageBody<'_>) {
    if app.session.view.read_mode {
        return;
    }
    maybe_refresh_cached_overview(app, ui);
    let doc_id = app.session.document_id();
    let Some((_, _, overview)) = app.canvas.editor_overview.as_ref().filter(|(id, _, _)| *id == doc_id) else {
        return;
    };
    let issues = parse_overview_issues(overview);
    if issues.is_empty() {
        return;
    }
    let (marks, _) = collect_underlines(layout, body.pages, &issues);
    if !marks.is_empty() {
        WritingUnderlines::new(tl!("Writing suggestions"), &marks).show_at(ui, body.rect);
    }
}

enum CardAsk {
    ApplyFix(String),
    OpenEditor,
    Dismiss,
}

/// Shows a floating inline suggestion card when hovering an underlined span or when the caret sits inside one.
pub(super) fn show_card(app: &mut WordApp, ui: &mut Ui, layout: &DocLayout, body: &PageBody<'_>) {
    if app.session.view.read_mode
        || app.modal_open()
        || app.ui.backstage
        || app.canvas.context_menu_open
        || app.keytips_active
        || app.canvas.drag_selecting()
        || crate::mini_toolbar::visible(app)
        || app.spelling_review.as_ref().is_some_and(|f| !f.is_overview())
    {
        app.canvas.editor_active_card = None;
        return;
    }

    let doc_id = app.session.document_id();
    let epoch = app.session.ime_body_epoch();
    let Some(issues) = app.canvas.editor_overview.as_ref().filter(|(id, _, _)| *id == doc_id).map(|(_, _, ov)| parse_overview_issues(ov)) else {
        app.canvas.editor_active_card = None;
        return;
    };
    if issues.is_empty() {
        app.canvas.editor_active_card = None;
        return;
    }

    let (_, spans) = collect_underlines(layout, body.pages, &issues);
    let pointer = ui.ctx().pointer_hover_pos();

    // Keep the open card alive while the pointer stays inside it.
    let hovered_open_card = pointer
        .and_then(|pt| app.canvas.editor_active_card.and_then(|(card_epoch, idx, rect)| (card_epoch == epoch && rect.contains(pt)).then_some(idx)));

    let hovered_span = pointer.and_then(|pt| spans.iter().find(|s| s.hit_rect.contains(pt)).map(|s| s.issue_idx));

    let caret_issue = if app.session.sel.is_collapsed() {
        let focus = &app.session.sel.focus;
        issues.iter().find(|i| i.start <= *focus && *focus <= i.end).map(|i| i.idx)
    } else {
        None
    };

    let active_idx = hovered_open_card.or(hovered_span).or_else(|| {
        let idx = caret_issue?;
        (app.canvas.editor_card_dismissed != Some((epoch, idx))).then_some(idx)
    });

    let Some(issue_idx) = active_idx else {
        app.canvas.editor_active_card = None;
        return;
    };
    let Some(issue) = issues.iter().find(|i| i.idx == issue_idx) else {
        app.canvas.editor_active_card = None;
        return;
    };

    let Some(anchor_rect) = spans
        .iter()
        .filter(|s| s.issue_idx == issue_idx)
        .map(|s| s.hit_rect)
        .reduce(|a, b| a.union(b))
        .map(|r| r.intersect(body.view.rect))
        .filter(|r| r.is_positive())
    else {
        app.canvas.editor_active_card = None;
        return;
    };

    let (_, _, cat_label, tone) = category_visual(&issue.category, &issue.rule_id);
    let mut open = true;
    let mut ask: Option<CardAsk> = None;

    let out = Popover::new(tl!("Writing suggestion"), Bind::bound(&mut open))
        .content_surface()
        .initial_focus(Initial::Keep)
        .escape(true)
        .dismiss(Dismiss::new().outside(Outside::Keep).commands(false).focus_left(false))
        .overlay(|overlay| overlay.anchor(Anchor::Rect(anchor_rect)).min_width(MinWidth::None))
        .show(ui, |ui, _| {
            Stack::new()
                .surface(SurfaceKind::Frame)
                .pad(Pad::Regular)
                .gap(Gap::Tight)
                .wrap_width(WrapWidth::Column)
                .id_salt(("writing_inline_card", issue.idx))
                .show(ui, |ui, _| {
                    Row::new().fill_width().align(RowAlign::SpaceBetween).show(ui, |ui, _| {
                        Badge::new(cat_label).variant(Variant::look(Emphasis::Soft, tone)).show(ui);
                        Row::new().gap(Gap::Tight).show(ui, |ui, _| {
                            if Button::new(tl!("Open Editor")).id_salt("inline_open_editor").show(ui).clicked() {
                                ask = Some(CardAsk::OpenEditor);
                            }
                            if Button::new(tl!("Dismiss")).id_salt("inline_dismiss").show(ui).clicked() {
                                ask = Some(CardAsk::Dismiss);
                            }
                        });
                    });
                    if !issue.title.is_empty() {
                        Text::new(issue.title.clone()).role(TypeRole::BodyStrong).show(ui);
                    }
                    if !issue.explanation.is_empty() {
                        Text::new(issue.explanation.clone()).shade(Shade::Muted).show(ui);
                    }
                    if !issue.suggestions.is_empty() {
                        Row::new().wrap(true).gap(Gap::Tight).show(ui, |ui, _| {
                            for (s_idx, suggestion) in issue.suggestions.iter().take(4).enumerate() {
                                let label = if suggestion.is_empty() { tl!("Remove").to_owned() } else { suggestion.clone() };
                                if Button::new(label)
                                    .variant(Variant::look(Emphasis::Outline, Tone::Accent))
                                    .id_salt(("inline_fix", issue.idx, s_idx))
                                    .show(ui)
                                    .clicked()
                                {
                                    ask = Some(CardAsk::ApplyFix(suggestion.clone()));
                                }
                            }
                        });
                    }
                });
        });

    if out.closed.is_some() || !open {
        app.canvas.editor_card_dismissed = Some((epoch, issue_idx));
        app.canvas.editor_active_card = None;
        return;
    }
    app.canvas.editor_active_card = Some((epoch, issue_idx, out.response.rect));

    let ctx = ui.ctx().clone();
    if let Some(ask) = ask {
        match ask {
            CardAsk::ApplyFix(replacement) => {
                let _ = app.run("review.applyEditorFix", json!({"start": issue.start_val, "end": issue.end_val, "replacement": replacement}));
                app.canvas.editor_active_card = None;
                app.canvas.focus_page(&ctx);
            }
            CardAsk::OpenEditor => {
                let _ = app.run("review.editor", json!({}));
                app.canvas.editor_active_card = None;
            }
            CardAsk::Dismiss => {
                app.canvas.editor_card_dismissed = Some((epoch, issue_idx));
                app.canvas.editor_active_card = None;
                app.canvas.focus_page(&ctx);
            }
        }
    }
}

/// Returns a context-menu-compatible issue JSON for any cached `editorOverview` issue under the caret.
pub(super) fn issue_at_caret(app: &WordApp) -> Option<Value> {
    let doc_id = app.session.document_id();
    let (_, _, overview) = app.canvas.editor_overview.as_ref().filter(|(id, _, _)| *id == doc_id)?;
    let issues = parse_overview_issues(overview);
    let focus = &app.session.sel.focus;
    let found = issues.into_iter().find(|i| i.start <= *focus && *focus <= i.end)?;
    let heading = if found.title.is_empty() { found.explanation.clone() } else { found.title.clone() };
    Some(json!({
        "kind": found.category,
        "message": heading,
        "suggestions": found.suggestions,
        "start": found.start_val,
        "end": found.end_val,
    }))
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable;
    use wordcraft_doc::{Document, Pos, StoryRef};
    use wordcraft_engine::{Selection, Session};

    use super::*;
    use crate::Services;

    fn app_with(text: &str) -> WordApp {
        WordApp::new(Session::new(Document::from_text(text)), Services::default())
    }

    fn frame(ui: &mut Ui, app: &mut WordApp) {
        let ctx = ui.ctx().clone();
        app.logic(&ctx);
        app.ui(ui);
    }

    #[test]
    fn issue_at_caret_matches_cached_overview_ranges_and_resets_on_document_switch() {
        let mut app = app_with("The brwn fox.");
        assert!(issue_at_caret(&app).is_none(), "no cached overview yet");

        let overview = app.execute("review.editorOverview", json!({})).unwrap();
        app.update_cached_overview(overview);

        // Caret outside "brwn" (bytes 4..8).
        app.session.sel = Selection::caret(Pos::body(0, 1));
        assert!(issue_at_caret(&app).is_none());

        // Caret inside "brwn" returns a context-menu-compatible issue payload.
        app.session.sel = Selection::caret(Pos::body(0, 6));
        let found = issue_at_caret(&app).expect("issue under caret expected");
        assert_eq!(found["kind"], "spelling");
        assert!(found["suggestions"].as_array().is_some_and(|s| !s.is_empty()));
        assert_eq!(found["start"]["off"], 4);
        assert_eq!(found["end"]["off"], 8);

        // Switching to a new document clears cached overview hits.
        app.run("file.new", json!({})).unwrap();
        assert!(issue_at_caret(&app).is_none());
    }

    #[test]
    fn collect_underlines_maps_non_native_categories_and_skips_native_duplicates() {
        let mut app = app_with("The brwn fox should utilize clarity.");
        let overview = json!({
            "issues": [
                {
                    "category": "spelling",
                    "ruleId": "proof.spelling",
                    "title": "Spelling",
                    "explanation": "Not in Dictionary",
                    "suggestions": ["brown"],
                    "start": {"story": "body", "path": [0], "off": 4},
                    "end": {"story": "body", "path": [0], "off": 8}
                },
                {
                    "category": "clarity",
                    "ruleId": "clarity.wordy",
                    "title": "Simplify phrasing",
                    "explanation": "Prefer shorter phrasing.",
                    "suggestions": ["use"],
                    "start": {"story": "body", "path": [0], "off": 20},
                    "end": {"story": "body", "path": [0], "off": 27}
                },
                {
                    "category": "style",
                    "ruleId": "style.tone_shift",
                    "title": "Tone mismatch",
                    "explanation": "Keep tone consistent.",
                    "suggestions": ["simplicity"],
                    "start": {"story": "body", "path": [0], "off": 28},
                    "end": {"story": "body", "path": [0], "off": 35}
                }
            ]
        });

        let parsed = parse_overview_issues(&overview);
        assert_eq!(parsed.len(), 3);

        let layout = app.session.layout();
        let placed: Vec<PlacedPage> = layout
            .pages
            .iter()
            .enumerate()
            .map(|(i, p)| PlacedPage::new(i, Rect::from_min_size(Pos2::ZERO, egui::vec2(p.w, p.h)), 1.0, (0.0, p.h)))
            .collect();
        let (marks, spans) = collect_underlines(&layout, &placed, &parsed);

        // All 3 issues expose screen hit rects ordered left-to-right on the first line.
        assert_eq!(spans.len(), 3);
        assert!(spans.iter().all(|s| s.hit_rect.is_positive()));
        assert!(spans[0].hit_rect.max.x < spans[1].hit_rect.min.x);
        assert!(spans[1].hit_rect.max.x < spans[2].hit_rect.min.x);

        // Native `para.issues` already draws the spelling wave, so `marks` contains only Clarity + Tone.
        assert_eq!(marks.len(), 2);
        assert!(matches!(marks[0].style, UnderlineKind::Dashed));
        assert!(matches!(marks[1].style, UnderlineKind::Dotted));
    }

    #[test]
    fn inline_suggestion_card_dismiss_and_fix_application_update_canvas_state() {
        let mut app = app_with("The brwn fox.");
        let overview = app.execute("review.editorOverview", json!({})).unwrap();
        let suggestion = overview["issues"][0]["suggestions"][0].as_str().unwrap().to_string();
        app.update_cached_overview(overview);
        app.session.sel = Selection::caret(Pos::body(0, 6));

        let mut h = crate::test_harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(frame, app);
        h.run_steps(4);

        let epoch = h.state().session.ime_body_epoch();
        assert!(matches!(h.state().canvas.editor_active_card, Some((e, 0, _)) if e == epoch), "caret inside issue opens inline card");
        assert!(h.query_all(egui_kittest::kittest::By::new().label("Dismiss")).next().is_some());
        assert!(h.query_all(egui_kittest::kittest::By::new().label(&suggestion)).next().is_some());

        // Dismissing keeps the card suppressed for the same `(epoch, issue_idx)`.
        h.get_by_label("Dismiss").click();
        h.run_steps(3);
        assert_eq!(h.state().canvas.editor_card_dismissed, Some((epoch, 0)));
        assert!(h.state().canvas.editor_active_card.is_none());
        assert!(h.query_all(egui_kittest::kittest::By::new().label("Dismiss")).next().is_none());

        // Reset dismissal for a second pass and apply the inline fix suggestion.
        h.state_mut().canvas.editor_card_dismissed = None;
        h.run_steps(3);
        assert!(h.state().canvas.editor_active_card.is_some());
        h.get_by_label(&suggestion).click();
        h.run_steps(4);

        assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), format!("The {suggestion} fox."));
        assert!(h.state().canvas.editor_active_card.is_none());
    }
}
