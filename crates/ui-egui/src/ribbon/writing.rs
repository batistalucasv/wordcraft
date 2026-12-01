use craft::keymap::CommandRef;
use craft::menu::ribbon::{RibbonGroup, RibbonRow};
use craft::ui::buttons::{Arrangement, Button, ToggleButton};
use craft::ui::contract::{Gap, Props as _, Show as _, ShowContainer as _};
use craft::ui::layout_components::Stack;
use craft::ui::menu::MenuItem;
use serde_json::json;

use super::WordApp;
use super::common::menu_button;
use super::language::language_menu;

const AUDIENCES: [(&str, &str); 3] = [("general", "General"), ("specialized", "Specialized"), ("technical_executive", "Technical / Executive")];

const FORMALITIES: [(&str, &str); 3] = [("informal", "Informal"), ("neutral", "Neutral"), ("formal", "Formal")];

const PRESETS: [(&str, &str); 5] =
    [("default", "Default"), ("academic", "Academic"), ("technical", "Technical"), ("marketing", "Marketing"), ("concise", "Concise")];

const LIVE_TRANSLATES: [(&str, &str); 4] = [("off", "Off"), ("en", "EN"), ("pt-BR", "PT-BR"), ("es", "ES")];

/// The Writing tab: assistant overview/fixes, writing goals, and proofing metrics.
pub(super) fn writing(row: &mut RibbonRow<'_>, app: &mut WordApp) {
    let prefs = app.session.writing_prefs.clone();
    let realtime = prefs.realtime;

    row.group(RibbonGroup::new("writing.assistant", tl!("Assistant").to_string(), crate::icons::spec("editor")), |ui| {
        Button::command(CommandRef::new("review.editor"))
            .label(tl!("Writing\nOverview").to_string())
            .icon(crate::icons::spec("editor"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Button::command(CommandRef::new("review.spelling"))
            .label(tl!("Step-by-Step\n(F7)").to_string())
            .icon(crate::icons::spec("spelling"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Button::command(CommandRef::with_params("review.applyAllEditorFixes", json!({})))
            .label(tl!("Apply All\nFixes").to_string())
            .icon(crate::icons::spec("check"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
            ToggleButton::command(CommandRef::with_params("review.writingPrefs", json!({"realtime": !realtime})))
                .label(tl!("Real-Time").to_string())
                .icon(crate::icons::spec("editor"))
                .selected(realtime)
                .show(ui);
            Button::command(CommandRef::new("review.editor")).label(tl!("Refresh").to_string()).icon(crate::icons::spec("update")).show(ui);
        });
    });

    row.group(RibbonGroup::new("writing.goals", tl!("Writing Goals").to_string(), crate::icons::spec("editor")), |ui| {
        Stack::new().gap(Gap::Tight).show(ui, |ui, _| {
            let audience_face = Button::new(tl!("Audience").to_string()).icon(crate::icons::spec("editor"));
            menu_button(ui, audience_face, tl!("Audience").to_string(), Some("review.writingPrefs"), |ui, _| {
                for (value, label) in AUDIENCES {
                    MenuItem::command(CommandRef::with_params("review.writingPrefs", json!({"audience": value})))
                        .label(tl!(label).to_string())
                        .radio_mark(prefs.audience == value)
                        .show(ui);
                }
            });

            let formality_face = Button::new(tl!("Formality").to_string()).icon(crate::icons::spec("editor"));
            menu_button(ui, formality_face, tl!("Formality").to_string(), Some("review.writingPrefs"), |ui, _| {
                for (value, label) in FORMALITIES {
                    MenuItem::command(CommandRef::with_params("review.writingPrefs", json!({"formality": value})))
                        .label(tl!(label).to_string())
                        .radio_mark(prefs.formality == value)
                        .show(ui);
                }
            });

            let preset_face = Button::new(tl!("Preset").to_string()).icon(crate::icons::spec("editor"));
            menu_button(ui, preset_face, tl!("Preset").to_string(), Some("review.writingPrefs"), |ui, _| {
                for (value, label) in PRESETS {
                    MenuItem::command(CommandRef::with_params("review.writingPrefs", json!({"preset": value})))
                        .label(tl!(label).to_string())
                        .radio_mark(prefs.preset == value)
                        .show(ui);
                }
            });
        });
    });

    row.group(RibbonGroup::new("writing.metrics", tl!("Proofing & Metrics").to_string(), crate::icons::spec("wordCount")), |ui| {
        Button::command(CommandRef::new("review.thesaurus"))
            .label(tl!("Thesaurus").to_string())
            .icon(crate::icons::spec("thesaurus"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Button::command(CommandRef::with_params("ui.dialog", json!({"name": "wordCount"})))
            .label(tl!("Word\nCount").to_string())
            .icon(crate::icons::spec("wordCount"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        let lang_face = Button::new(tl!("Language").to_string()).icon(crate::icons::spec("language")).arrangement(Arrangement::Stacked);
        menu_button(ui, lang_face, tl!("Language").to_string(), None, |ui, _| language_menu(ui, app));
        Button::command(CommandRef::new("review.addToDictionary"))
            .label(tl!("Add to\nDictionary").to_string())
            .icon(crate::icons::spec("spelling"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });

    row.group(RibbonGroup::new("writing.translate", tl!("Translate").to_string(), crate::icons::spec("translate")), |ui| {
        let live_face = Button::new(tl!("Live Translate").to_string()).icon(crate::icons::spec("translate")).arrangement(Arrangement::Stacked);
        menu_button(ui, live_face, tl!("Live Translate").to_string(), Some("review.writingPrefs"), |ui, _| {
            for (value, label) in LIVE_TRANSLATES {
                MenuItem::command(CommandRef::with_params("review.writingPrefs", json!({"liveTranslate": value})))
                    .label(tl!(label).to_string())
                    .radio_mark(prefs.live_translate == value)
                    .show(ui);
            }
        });
        Button::command(CommandRef::new("review.translateSelection"))
            .label(tl!("Translate\nSelection").to_string())
            .icon(crate::icons::spec("translate"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });

    row.group(RibbonGroup::new("writing.styleGuide", tl!("Style Guide").to_string(), crate::icons::spec("editor")), |ui| {
        Button::command(CommandRef::new("ui.importStyleGuide"))
            .label(tl!("Import\nJSON…").to_string())
            .icon(crate::icons::spec("open"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Button::command(CommandRef::new("ui.exportStyleGuide"))
            .label(tl!("Export\nJSON…").to_string())
            .icon(crate::icons::spec("save"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Button::command(CommandRef::new("review.clearStyleGuide"))
            .label(tl!("Clear\nStyle").to_string())
            .icon(crate::icons::spec("clear"))
            .enabled(prefs.style_guide.is_some())
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
}
