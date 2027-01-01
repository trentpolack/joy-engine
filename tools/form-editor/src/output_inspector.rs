// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The Output inspector's controls (UI module): the SHOW menu above the preview (every output together, or one named
//! `output` or `inspect` snapshot) with a note on how it relates to Export, and the ATTRIBUTES panel below it (a button
//! that opens its domain and visualization menus, paging, selection readout, and a read-only table whose index buttons
//! select elements).

use joy_engine::development::page::{
    self,
    Action,
    PageUi,
    Tone,
};

use crate::output_inspection::{
    ALL_OUTPUTS_LABEL,
    OutputInspection,
};
use crate::page_controls::choice_with_tip;
use crate::rendering::viewport::Viewport;

/// Arrows for the page buttons.
const PREVIOUS_ICON: &str = r#"<svg viewBox="0 0 16 16"><path d="M10 3.5L5.5 8l4.5 4.5"/></svg>"#;
const NEXT_ICON: &str = r#"<svg viewBox="0 0 16 16"><path d="M6 3.5L10.5 8 6 12.5"/></svg>"#;

/// What the VIEW menu calls the preview without an attribute visualization.
const MATERIAL_VIEW_LABEL: &str = "Material";

/// The SHOW toolbar above the preview. Returns the preview's error when it rejects the chosen output.
pub fn result_toolbar(
    ui: &mut PageUi<'_>,
    inspection: &mut OutputInspection,
    viewport: &mut Viewport,
) -> Option<String> {
    let (_, chosen) = page::element(ui, "div", "form-toolbar bar", "output-toolbar", |ui| {
        ui.class("form-mono").text("SHOW");
        let choices = inspection.output_choices();
        // An output that is gone shows as every output together.
        let current = choices.iter().find(|(name, _)| name == inspection.output());
        let current = current.map_or(ALL_OUTPUTS_LABEL, |(name, _)| name.as_str());
        let chosen = choice_with_tip(
            ui,
            "output-select",
            current,
            &choices,
            !inspection.pending(),
            Some("Preview every output together, or one named output() or inspect() snapshot"),
        );
        page::label(ui, "form-mono form-toolbar-note", "output-kind", inspection.kind());
        chosen.map(str::to_owned)
    });
    chosen.and_then(|name| inspection.choose_output(&name, viewport).err())
}

/// The ATTRIBUTES panel below the preview, which `open` shows or hides.
pub fn attribute_panel(
    ui: &mut PageUi<'_>,
    inspection: &mut OutputInspection,
    viewport: &mut Viewport,
    open: &mut bool,
) {
    page::element(ui, "section", "form-attributes bar", "attribute-panel", |ui| {
        // The whole heading is one button, so the panel opens wherever the author clicks.
        let hint = if *open { "Hide the attribute table" } else { "Show the attribute table" };
        let classes = if *open { "form-attributes-heading open" } else { "form-attributes-heading" };
        let (heading, ()) = page::element(ui, "button", classes, "attributes", |ui| {
            ui.class("form-triangle").element("i", |_| {});
            ui.class("form-attributes-title").text("ATTRIBUTES");
            ui.class("form-mono").text(inspection.summary());
        });
        page::set_attribute(ui, heading.node(), "aria-expanded", Some(if *open { "true" } else { "false" }));
        ui.tooltip(&heading, hint);
        if heading.clicked() {
            *open = !*open;
        }
        if *open {
            attribute_controls(ui, inspection, viewport);
            attribute_table(ui, inspection, viewport);
        }
    });
}

/// The domain and visualization menus, paging, and readouts.
fn attribute_controls(ui: &mut PageUi<'_>, inspection: &mut OutputInspection, viewport: &mut Viewport) {
    let enabled = !inspection.pending();
    ui.class("form-attribute-controls").id("controls").element("div", |ui| {
        let domains = inspection.domains();
        let options: Vec<(String, String)> =
            domains.iter().map(|domain| (domain.name().to_owned(), domain.name().to_uppercase())).collect();
        let current = inspection.domain().name();
        let chosen = choice_with_tip(ui, "attribute-domain", current, &options, enabled, None);
        if let Some(domain) = domains.into_iter().find(|domain| chosen == Some(domain.name())) {
            inspection.choose_domain(domain, viewport);
        }
        ui.class("form-mono").text("VIEW");
        let label = |name: String| if name.is_empty() { MATERIAL_VIEW_LABEL.to_owned() } else { name };
        let options: Vec<(String, String)> =
            inspection.view_names().into_iter().map(|name| (name.clone(), label(name))).collect();
        let chosen =
            choice_with_tip(ui, "attribute-view", inspection.view(), &options, enabled, None).map(str::to_owned);
        if let Some(view) = chosen {
            inspection.choose_view(&view, viewport);
        }
        page::label(ui, "form-selection", "attribute-selection", &inspection.selection_info());
        page::label(ui, "form-mono", "attribute-range", inspection.range());
        ui.class("form-attribute-pages").id("pages").element("div", |ui| {
            let previous = Action::new("attribute-previous", "")
                .icon(PREVIOUS_ICON)
                .enabled(enabled && inspection.has_previous_page())
                .tip("Previous attribute page");
            if previous.clicked(ui) {
                inspection.previous_page();
            }
            let next = Action::new("attribute-next", "")
                .icon(NEXT_ICON)
                .enabled(enabled && inspection.has_next_page())
                .tip("Next attribute page");
            if next.clicked(ui) {
                inspection.next_page();
            }
        });
    });
}

/// The read-only table; its index buttons select elements.
fn attribute_table(ui: &mut PageUi<'_>, inspection: &mut OutputInspection, viewport: &mut Viewport) {
    let headings = inspection.headings();
    let rows = inspection.rows();
    let widths = column_widths(&headings, &rows);
    let selected = inspection.selected();
    let domain = inspection.domain().name();
    let enabled = !inspection.pending();
    let mut clicked = None;
    // The headings stay in place above the rows, so they are a table of their own with the same column widths.
    page::element(ui, "div", "form-table-scroll", "attribute-table", |ui| {
        ui.class("form-table-columns").style(&format!("min-width: {}px", widths.iter().sum::<usize>())).element(
            "div",
            |ui| {
                ui.class("form-table").id("headings").element("table", |ui| {
                    ui.element("tr", |ui| {
                        for (column, (heading, width)) in headings.iter().zip(&widths).enumerate() {
                            ui.id(column).style(&format!("width: {width}px")).element("th", |ui| ui.text(heading));
                        }
                    });
                });
                ui.class("form-table-rows").id("rows").element("div", |ui| {
                    ui.class("form-table").element("table", |ui| {
                        ui.element("tbody", |ui| {
                            for (index, cells) in &rows {
                                let is_selected = selected == Some(*index);
                                ui.class(if is_selected { "selected" } else { "" }).id(index).element("tr", |ui| {
                                    ui.id("index").style(&format!("width: {}px", widths[0])).element("td", |ui| {
                                        let select = Action::new(&format!("element:{index}"), &index.to_string())
                                            .tone(Tone::Quiet)
                                            .pressed(is_selected)
                                            .enabled(enabled)
                                            .tip(&format!("Select {domain} {index}"))
                                            .clicked(ui);
                                        if select {
                                            clicked = Some(*index);
                                        }
                                    });
                                    for (column, (cell, heading)) in
                                        cells.iter().zip(headings.iter().skip(1)).enumerate()
                                    {
                                        let width = format!("width: {}px", widths[column + 1]);
                                        let (shown, _) = ui.id(column).style(&width).element("td", |ui| ui.text(cell));
                                        // Only the hovered cell gets its tooltip, rather than one for each of a page's hundreds.
                                        if shown.hovered() {
                                            ui.tooltip(&shown, &format!("{heading}: {cell}"));
                                        }
                                    }
                                });
                            }
                        });
                    });
                });
            },
        );
    });
    if let Some(index) = clicked {
        inspection.select(Some(index), viewport);
    }
}

/// Each column's width in logical pixels, which its longest text on this page sets; the first is the index buttons'.
fn column_widths(headings: &[String], rows: &[(usize, Vec<String>)]) -> Vec<usize> {
    // The table's monospace characters at their size in the style sheet, and the space around a cell's text.
    const CHARACTER_WIDTH: usize = 6;
    const CELL_SPACE: usize = 24;
    const INDEX_WIDTH: usize = 72;
    let text_width = |text: &String| (text.chars().count() * CHARACTER_WIDTH) + CELL_SPACE;
    let widths = headings.iter().enumerate().map(|(column, heading)| {
        let cells = rows.iter().filter_map(|(_, cells)| cells.get(column.checked_sub(1)?));
        let widest = cells.map(text_width).max().unwrap_or_default().max(text_width(heading));
        if column == 0 { widest.max(INDEX_WIDTH) } else { widest }
    });
    widths.collect()
}
