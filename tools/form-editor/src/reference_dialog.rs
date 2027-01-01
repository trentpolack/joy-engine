// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The FORM SCRIPT documentation dialog (UI module), with two separate pages: the Script Reference (the language field
//! guide) and Recipes (searchable, appendable starting points from `script_guide`). Each page opens on its own and
//! links to the other. Appending a recipe never replaces source or touches parameters.

use std::sync::OnceLock;

use joy_engine::development::page::{
    self,
    Action,
    PageFields,
    PageUi,
    TextField,
    Tone,
};

use crate::page_controls::{
    escape_markup,
    guidance,
    pressed_backdrop,
};
use crate::script_guide::{
    RECIPES,
    matching_recipes,
};

/// The dialog's name on the page.
const DIALOG: &str = "form-reference";

/// A block of the field guide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceBlock {
    /// A section heading.
    Heading,
    /// Prose with `code` spans.
    Paragraph,
    /// A code sample.
    Code,
}

/// The field guide's introduction.
pub const INTRODUCTION: &str = "Build geometry values, combine them, and output what you want to see. Nothing draws until you `output` it. Distances use your own units, Y points up, and angles are in radians. Comments start with `#` or `//`.";

/// The field guide after the recipes: headings, paragraphs (with `code` spans), and code blocks, in order.
pub const REFERENCE: &[(ReferenceBlock, &str)] = &[
    (ReferenceBlock::Heading, "MAKE SOMETHING"),
    (
        ReferenceBlock::Code,
        "const stone = rgba(0.62, 0.6, 0.55, 1)
const base = color(box(4, 1, 4), stone)
const dome = translate(sphere(1.5, 24), vector(0, 1.5, 0))
const pillar = place(meshBox(0.4, 3, 0.4), vector(1.6, 2, 1.6))
output(\"Shrine\", merge(base, dome, pillar))",
    ),
    (
        ReferenceBlock::Paragraph,
        "Every constructor returns geometry: `box(width, height, depth)`, `sphere(radius[, segments])`, `grid(columns, rows, width, depth)`, `revolve`, `tube`, `geometry()`, and `place(mesh, position[, rotation, scale])`. `translate`, `rotate`, `scale`, `color(g, rgba)`, and `material(g, material)` change geometry in place and return it, so calls nest. `merge(a, b, …)` combines parts into new geometry; `append(target, part)` adds to existing geometry. Each part keeps its colors, materials, and attributes. Geometry without a color shows FORM's orange tint.",
    ),
    (
        ReferenceBlock::Paragraph,
        "`output(\"Name\", value)` adds a result to the build; `inspect(\"Name\", value)` keeps a snapshot for inspection only. Choose one under SHOW above the preview, then open ATTRIBUTES. Export always includes every output and never an inspect snapshot.",
    ),
    (ReferenceBlock::Heading, "DECIDE AND ITERATE"),
    (
        ReferenceBlock::Code,
        "let count = 0
for i in 0..12 {
  if i % 3 == 0 AND NOT (i == 6) {
    count += 1
  } else if i > 9 OR i == 1 {
    count -= 1
  } else {
    count *= 1
  }
}",
    ),
    (
        ReferenceBlock::Paragraph,
        "Comparisons produce `true` or `false`, and `if` requires them; compare numbers explicitly (`count > 0`). `AND`, `OR`, and `NOT` are written in capitals and skip the right side once the answer is known. `number(flag)` turns true and false into 1 and 0. `let` declares a variable in the current block; `name = value` and `+=`, `-=`, `*=`, `/=` update the nearest existing one, so loops can count. Parameters and loop bindings are read-only. `const` declares immutable values: a constant read from geometry or instances holds a frozen snapshot and leaves the source variable editable. Use `copy(value)` for an editable copy of a constant.",
    ),
    (
        ReferenceBlock::Code,
        "const placements = [{x: 0, height: 2}, {x: 3, height: 4}]
let towers = geometry()
foreach placement in placements {
  append(towers, place(box(1, placement.height, 1), vector(placement.x, placement.height/2, 0)))
}
output(\"Towers\", towers)",
    ),
    (
        ReferenceBlock::Paragraph,
        "`for index in start..end` visits ascending integer indices, excluding end. `foreach item in collection` visits list, vector, or color values in order. Both evaluate their input once and allow at most 150,000 iterations. Use `wrangle` to edit geometry or retained instance attributes.",
    ),
    (ReferenceBlock::Heading, "NAME YOUR CHOICES"),
    (
        ReferenceBlock::Code,
        "enum Roof {
  Flat,
  Gable,
  Dome
}
param roof = Roof.Gable
param sign = \"OPEN\"
const heights = {Flat: 0.2, Gable: 1.5, Dome: 2}
match roof {
  case Roof.Flat, Roof.Gable { const pitch = heights[roof] }
  else { const pitch = 0 }
}
const widths = [2, 4, 8]
const widest = widths[itemCount(widths) - 1]",
    ),
    (
        ReferenceBlock::Paragraph,
        "Enums name choices; `param roof = Roof.Gable` becomes a choice control. Text compares with `==`, and an enum member equals its name as text. `param style = \"Brick\" meta(options=[\"Brick\", \"Glass\"])` reads as the chosen text; `param sign = \"OPEN\"` is free text. Records `{key: value}` and lists `[a, b]` hold numbers, text, true/false, and nested records; read them with `record.key`, `record[key]` (text or enum), and `list[index]`.",
    ),
    (ReferenceBlock::Heading, "REUSE IT"),
    (
        ReferenceBlock::Code,
        "use \"parts/kit.form\" as kit

fn column(height) {
  return translate(box(0.4, height, 0.4), vector(0, height / 2, 0))
}

fn add_columns(ref target, count) {
  for i in 0..count {
    append(target, translate(column(3), vector(i * 2, 0, 0)))
  }
}

let colonnade = kit.base(10)
add_columns(ref colonnade, 5)
output(\"Colonnade\", colonnade)",
    ),
    (
        ReferenceBlock::Paragraph,
        "Functions are declared at the top level with `fn`, can appear anywhere in the script, and `return` a value. Arguments are copies, so a function never changes your geometry by accident; mark a parameter `ref` (and pass `ref name`) to edit the caller's variable in place. Functions read script-level variables and parameters but cannot assign them. `use \"path.form\" as kit` loads another script's functions, enums, and constants relative to this script's folder; modules declare only `fn`, `enum`, `const`, `let`, and `use`.",
    ),
    (ReferenceBlock::Heading, "GEOMETRY YOU CAN KEEP WORKING ON"),
    (
        ReferenceBlock::Code,
        "let g = grid(24, 24, 12, 12)
addAttribute(g, \"points\", \"density\", 0)
color(g, rgba(1,1,1,1))
wrangle points in g as point {
  point.position += vector(0, noise(point.position.x, point.position.z, 7777), 0)
  point.density = smoothstep(-0.5, 0.5, point.position.y)
  if point.density > 0.5 { point.color = rgba(1, 0.4, 0.2, 1) }
}
output(\"Surface\", g)",
    ),
    (
        ReferenceBlock::Paragraph,
        "Wrangle `points`, `faces`, `corners`, or `instances`; `point.index` is the current element. Declare fields first with `addAttribute(g, \"points\", \"density\", 0)`; attributes hold numbers, XYZ vectors, RGBA colors, text, enum members, or true/false and keep their type. `face.material = steel` assigns materials per face. Use `corner.uv = vector(u,v,0)` on corners for seams. Position edits clear authored normals; write normals afterward.",
    ),
    (
        ReferenceBlock::Paragraph,
        "`addPoint(g, position[, {kind: \"tree\", seed: 4}])` returns the new index and sets point attributes from the record. `addFace(g, a, b, c)` connects points. `removePoint` and `removeFace` compact indices. `attribute(g, domain, name, index)`, `setAttribute(g, domain, name, index, value)`, `hasAttribute`, and `removeAttribute` work outside wrangles. Isolated points with attributes are placements hosts read (for example an `object` path to spawn). Custom attributes reach the build per vertex and per triangle.",
    ),
    (
        ReferenceBlock::Paragraph,
        "`revolve(profile, segments)` turns ordered `vector(radius,height,0)` points around Y (3–96 segments). `tube(path, radius, sides)` sweeps ordered XYZ points with 3–64 sides. `smoothNormals(g)` returns a copy with averaged point normals. `scatter(g, count, seed[, \"density\"])` samples surfaces. `instances(source, sites[, material])` retains a source and placements driven by `point.position`, `point.rotation`, `point.scale`, and `point.color`; `realize(instances)` turns them into geometry.",
    ),
    (ReferenceBlock::Heading, "MAKE IT YOURS"),
    (
        ReferenceBlock::Code,
        "project meta(name=\"Wave study\",
  info=\"SURFACE STUDY\", title=\"MAKE WAVES.\")

param plank = meshBox(1, 0.2, 2)
param finish = materialPbr(rgba(0.9, 0.4, 0.2, 1), 0, 0.6)
param height = 3 meta(min=0, max=10, step=0.1)
param lit = true
param tint = rgba(1, 0.4, 0.2, 1)

const bent = deform(plank, x, y + x*x, z)
let boards = merge(place(plank, vector(0, 1, 0)), place(bent, vector(3, 0, 0)))
material(boards, finish)
if lit { color(boards, tint) }
output(\"Boards\", boards)",
    ),
    (
        ReferenceBlock::Paragraph,
        "Metadata controls the saved name and preview heading. Parameters infer number, vector, color, true/false, text, choice, mesh, or material controls from their defaults; use component names such as `.x` or `.r` in expressions. Bounds keep defaults and editor values in range. Parameters are declared at the top level. Palette materials from the inspector are assigned by name: `material(g, \"Steel\")`.",
    ),
    (ReferenceBlock::Heading, "A LITTLE MATH"),
    (
        ReferenceBlock::Code,
        "+ - * / % ^     == != < > <= >=     AND OR NOT
pi tau e
sin cos tan atan2 abs sqrt floor ceil round
exp log min(a,b) max(a,b) pow(a,b)
clamp(x,low,high) mix(a,b,t) smoothstep(low,high,x)
noise(x,y,z) # -1–1
vector(x,y,z) rgba(r,g,b,a) length normalize dot cross
seed(42)
rand() # 0–1, deterministic each run",
    ),
    (
        ReferenceBlock::Paragraph,
        "Vectors and colors support `+ - * /` with each other or with numbers. Colors are linear: RGB may exceed one for HDR glow; alpha is 0–1. Use `floor()` for calculated range bounds. Scripts cannot access the network or JavaScript; modules are read through the host.",
    ),
];

/// The budgets line at the end of the guide.
pub const LIMITS: &str = "Limits: 150,000 vertices · 180,000 triangles · 2 million operations · 2 second worker timeout. Point previews sample at most 40,000 markers; exports contain every point.";

/// A page of the documentation dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferencePage {
    /// The FORM SCRIPT language field guide.
    ScriptReference,
    /// Searchable recipes to append to the script.
    Recipes,
}

impl ReferencePage {
    /// The page's name, as its button and caption read.
    pub fn title(self) -> &'static str {
        match self {
            Self::ScriptReference => "Script Reference",
            Self::Recipes => "Recipes",
        }
    }

    /// What the page says in large letters.
    fn headline(self) -> &'static str {
        match self {
            Self::ScriptReference => "A FEW WORDS.\nINFINITE WHAT-IFS.",
            Self::Recipes => "FIND A\nSTARTING POINT.",
        }
    }

    /// The other page, which the header links to.
    fn other(self) -> Self {
        match self {
            Self::ScriptReference => Self::Recipes,
            Self::Recipes => Self::ScriptReference,
        }
    }
}

/// The dialog's state: the open page (if any) and the recipe search.
#[derive(Clone, Debug, Default)]
pub struct ReferenceDialog {
    page: Option<ReferencePage>,
    /// Recipe search text.
    pub search: String,
}

impl ReferenceDialog {
    /// Open the Script Reference page (Script Reference, or `?`).
    pub fn open(&mut self) {
        self.page = Some(ReferencePage::ScriptReference);
    }

    /// Open the Recipes page.
    pub fn open_recipes(&mut self) {
        self.page = Some(ReferencePage::Recipes);
    }

    /// Whether a page is open.
    pub fn is_open(&self) -> bool {
        self.page.is_some()
    }

    /// The open page.
    pub fn page(&self) -> Option<ReferencePage> {
        self.page
    }

    /// Close the dialog.
    pub fn close(&mut self) {
        self.page = None;
    }

    /// Build the open page; returns the index of a recipe to append.
    pub fn build(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) -> Option<usize> {
        // The page keeps the dialog while it is closed, so that closing it gives the keyboard back.
        let shown = self.page;
        let page = shown.unwrap_or(ReferencePage::ScriptReference);
        let mut open = self.is_open();
        let mut appended = None;
        page::dialog(ui, DIALOG, "FORM SCRIPT", &mut open, |ui| {
            ui.class("form-reference-heading").id("heading").element("header", |ui| {
                ui.class("spread").element("div", |ui| {
                    page::label(ui, "form-kicker", "reference-page", page.title());
                    ui.class("form-headline").text(page.headline());
                });
                let other = page.other();
                let link = Action::new("reference-other", other.title());
                if link.tip(&format!("Open {}", other.title())).clicked(ui) {
                    self.page = Some(other);
                }
            });
            // Each page keeps its own scroll position.
            ui.class("form-reference-body scroll").id(page.title()).element("div", |ui| match page {
                ReferencePage::ScriptReference => {
                    ui.class("form-guide").html(script_reference_markup());
                }
                ReferencePage::Recipes => appended = recipes_page(ui, &mut self.search),
            });
        });
        let dismissed = !open || pressed_backdrop(ui, fields, DIALOG);
        if shown.is_some() && (dismissed || appended.is_some()) {
            self.page = None;
        }
        appended
    }
}

/// The Script Reference page: the introduction, the field guide, and the limits.
fn script_reference_markup() -> &'static str {
    static MARKUP: OnceLock<String> = OnceLock::new();
    MARKUP.get_or_init(|| {
        let mut markup = format!("<p>{}</p>", paragraph_markup(INTRODUCTION));
        for (kind, text) in REFERENCE {
            markup.push_str(&match kind {
                ReferenceBlock::Heading => format!("<h3>{}</h3>", escape_markup(text)),
                ReferenceBlock::Paragraph => format!("<p>{}</p>", paragraph_markup(text)),
                ReferenceBlock::Code => format!("<pre>{}</pre>", escape_markup(text)),
            });
        }
        markup.push_str(&format!("<p class=\"form-limits\">{LIMITS}</p>"));
        markup
    })
}

/// The Recipes page: a search field and a card per matching recipe. Returns a recipe to append.
fn recipes_page(ui: &mut PageUi<'_>, search: &mut String) -> Option<usize> {
    let mut appended = None;
    guidance(ui, "Append a recipe to the end of your script; nothing you wrote is replaced.");
    TextField::live("recipe-search", search, "Search recipes: surface, attributes, topology, assembly…", ui);
    let matches = matching_recipes(search);
    if matches.is_empty() {
        page::empty(ui, "No matching recipes. Try geometry, field, or assembly.");
    }
    ui.class("form-recipes").id("recipes").element("div", |ui| {
        for index in matches {
            let recipe = &RECIPES[index];
            ui.class("form-recipe").id(index).element("section", |ui| {
                ui.element("h3", |ui| ui.text(recipe.title));
                guidance(ui, recipe.description);
                ui.element("pre", |ui| ui.text(recipe.code_for("study")));
                let append = Action::new(&format!("append-recipe:{index}"), "Append recipe")
                    .tone(Tone::Primary)
                    .tip(&format!("Append {}", recipe.title))
                    .clicked(ui);
                if append {
                    appended = Some(index);
                }
            });
        }
    });
    appended
}

/// Prose with its `code` spans marked up.
fn paragraph_markup(text: &str) -> String {
    let parts = text.split('`').enumerate();
    parts
        .map(|(index, part)| {
            let part = escape_markup(part);
            if index % 2 == 1 { format!("<code>{part}</code>") } else { part }
        })
        .collect()
}
