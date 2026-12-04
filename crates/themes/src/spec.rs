//! Normalized [`ThemeSpec`] and mode-resolved [`ResolvedPalette`].

use std::collections::{
   BTreeMap,
   HashSet,
};

use crate::{
   aliases::build_token_map,
   color::{
      Color,
      parse_number,
   },
   css::{
      ContainerBlock,
      ThemeMeta,
      ThemeMode,
      parse_css,
      resolve_all_vars,
   },
   manifest::ThemeManifest,
};

const MAX_IMPORT_DEPTH: usize = 4;
const MAX_IMPORTS: usize = 16;

/// Platform-agnostic theme specification before resolving against Discord's
/// current dark/light mode.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThemeSpec {
   pub meta:         ThemeMeta,
   pub imports:      Vec<String>,
   pub properties:   BTreeMap<String, String>,
   pub root:         BTreeMap<String, String>,
   pub dark:         BTreeMap<String, String>,
   pub light:        BTreeMap<String, String>,
   pub containers:   Vec<ContainerBlock>,
   pub radius_scale: Option<f32>,
   pub font_primary: Option<String>,
   pub font_code:    Option<String>,
}

/// Structural GPUI panel card styling derived from `--gap`, `--radius-lg`,
/// and `--border-thickness`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelStyle {
   pub gap:          f32,
   pub radius:       f32,
   pub border_width: f32,
   pub frame_color:  Color,
   pub panel_color:  Color,
   pub border_color: Color,
}

/// Fully resolved token table and controls for a concrete [`ThemeMode`].
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedPalette {
   pub mode:         ThemeMode,
   pub tokens:       BTreeMap<String, Color>,
   pub radius_scale: Option<f32>,
   pub panel_style:  Option<PanelStyle>,
   pub font_primary: Option<String>,
   pub font_code:    Option<String>,
}

impl ResolvedPalette {
   #[must_use]
   #[allow(clippy::missing_const_for_fn)] // BTreeMap::is_empty is not const on stable
   pub fn is_active(&self) -> bool {
      !self.tokens.is_empty()
         || self.radius_scale.is_some()
         || self.panel_style.is_some()
         || self.font_primary.is_some()
         || self.font_code.is_some()
   }
}

fn extract_panel_style(
   vars: &BTreeMap<String, String>,
   tokens: &BTreeMap<String, Color>,
   mode: ThemeMode,
) -> Option<PanelStyle> {
   let raw_gap = vars
      .get("--sunbird-panel-gap")
      .or_else(|| vars.get("--gap"))
      .map(String::as_str);
   let gap = parse_float(raw_gap, 1.0..=32.0)?.clamp(4.0, 16.0);
   let radius = parse_float(
      vars
         .get("--sunbird-panel-radius")
         .or_else(|| vars.get("--radius-lg"))
         .map(String::as_str),
      1.0..=32.0,
   )
   .unwrap_or(12.0)
   .clamp(4.0, 20.0);
   let border_width = parse_float(
      vars
         .get("--sunbird-panel-border")
         .or_else(|| vars.get("--border-thickness"))
         .map(String::as_str),
      0.0..=4.0,
   )
   .unwrap_or(1.0)
   .clamp(0.0, 3.0);
   let panel_color = tokens
      .get("background-base-lower")
      .or_else(|| tokens.get("background-base-low"))
      .copied()
      .unwrap_or_else(|| Color::rgb(0x16, 0x18, 0x1d));
   let step = match mode {
      ThemeMode::Dark => 0.035_f32,
      ThemeMode::Light => -0.035_f32,
   };
   let mut frame_color = tokens
      .get("app-frame-background")
      .or_else(|| tokens.get("background-surface-high"))
      .copied()
      .unwrap_or_else(|| panel_color.shift_lightness(step));
   if frame_color == panel_color {
      frame_color = panel_color.shift_lightness(step);
   }
   let border_step = match mode {
      ThemeMode::Dark => 0.10_f32,
      ThemeMode::Light => -0.10_f32,
   };
   let mut border_color = tokens
      .get("border-subtle")
      .or_else(|| tokens.get("border-normal"))
      .copied()
      .unwrap_or_else(|| panel_color.shift_lightness(border_step));
   if border_color.a < 110 {
      border_color = border_color.with_alpha(110);
   }
   Some(PanelStyle {
      gap,
      radius,
      border_width,
      frame_color,
      panel_color,
      border_color,
   })
}

fn parse_float(raw: Option<&str>, range: std::ops::RangeInclusive<f32>) -> Option<f32> {
   let (v, unit) = parse_number(raw?.trim())?;
   let v = if unit.starts_with('%') { v / 100.0 } else { v };
   range.contains(&v).then_some(v)
}

fn extract_radius_scale(vars: &BTreeMap<String, String>) -> Option<f32> {
   parse_float(vars.get("--radius-scale").map(String::as_str), 0.0..=2.5)
}

fn is_generic_or_default_font(name: &str) -> bool {
   matches!(
      name.to_ascii_lowercase().as_str(),
      "" | "gg sans"
         | "abc ginto"
         | "abc ginto nord"
         | "gg sans mono"
         | "sans-serif"
         | "serif"
         | "monospace"
         | "system-ui"
         | "ui-sans-serif"
         | "ui-monospace"
         | "cursive"
         | "fantasy"
         | "emoji"
         | "math"
         | "fangsong"
         | "inherit"
         | "initial"
         | "unset"
   )
}

fn extract_font_family(raw: Option<&str>) -> Option<String> {
   let raw = raw?;
   for part in raw.split(',') {
      let cleaned = part.trim().trim_matches(|c| c == '"' || c == '\'').trim();
      if !is_generic_or_default_font(cleaned) {
         return Some(cleaned.to_owned());
      }
   }
   None
}

fn spec_from_parsed(parsed: crate::css::ParsedCss) -> ThemeSpec {
   let radius_scale = extract_radius_scale(&parsed.root);
   let font_primary = extract_font_family(
      parsed
         .root
         .get("--font-primary")
         .or_else(|| parsed.root.get("--font-display"))
         .or_else(|| parsed.root.get("--font"))
         .map(String::as_str),
   );
   let font_code = extract_font_family(
      parsed
         .root
         .get("--font-code")
         .or_else(|| parsed.root.get("--code-font"))
         .map(String::as_str),
   );
   ThemeSpec {
      meta: parsed.meta,
      imports: parsed.imports,
      properties: parsed.properties,
      root: parsed.root,
      dark: parsed.dark,
      light: parsed.light,
      containers: parsed.containers,
      radius_scale,
      font_primary,
      font_code,
   }
}

struct ImportResolver<'a, F> {
   fetch:     &'a mut F,
   visited:   HashSet<String>,
   collected: Vec<String>,
   count:     usize,
}

impl<F: FnMut(&str) -> Option<String>> ImportResolver<'_, F> {
   fn expand(&mut self, css: &str, depth: usize) -> ThemeSpec {
      let parsed = parse_css(css);
      let top = spec_from_parsed(parsed);
      if depth >= MAX_IMPORT_DEPTH || top.imports.is_empty() {
         return top;
      }
      let mut merged_imports: Option<ThemeSpec> = None;
      for url in &top.imports {
         if !self.collected.iter().any(|seen| seen == url) {
            self.collected.push(url.clone());
         }
         if self.count >= MAX_IMPORTS || !self.visited.insert(url.clone()) {
            continue;
         }
         self.count += 1;
         if let Some(imported_css) = (self.fetch)(url) {
            let child = self.expand(&imported_css, depth + 1);
            merged_imports = Some(match merged_imports {
               Some(acc) => acc.merge(&child),
               None => child,
            });
         }
      }
      match merged_imports {
         Some(base) => {
            let mut combined = base.merge(&top);
            combined.meta = top.meta;
            combined
         },
         None => top,
      }
   }
}

impl ThemeSpec {
   /// Parses a `.theme.css` stylesheet without resolving `@import`s.
   #[must_use]
   pub fn parse_css(css: &str) -> Self {
      spec_from_parsed(parse_css(css))
   }

   /// Parses a `.theme.css` stylesheet, resolving `@import` rules via `fetch`
   /// with cycle detection, depth limits, and total-import caps.
   pub fn parse_css_with_imports<F>(css: &str, mut fetch: F) -> Self
   where
      F: FnMut(&str) -> Option<String>,
   {
      let mut resolver = ImportResolver {
         fetch:     &mut fetch,
         visited:   HashSet::new(),
         collected: Vec::new(),
         count:     0,
      };
      let mut spec = resolver.expand(css, 0);
      spec.imports = resolver.collected;
      spec
   }

   /// Parses a `.theme.json` manifest.
   pub fn parse_json(json: &str) -> Result<Self, serde_json::Error> {
      let manifest: ThemeManifest = serde_json::from_str(json)?;
      Ok(Self::from(manifest))
   }

   /// Parses either `.theme.json` or `.theme.css` based on file extension.
   pub fn parse_file(file_name: &str, content: &str) -> Result<Self, String> {
      if file_name.to_ascii_lowercase().ends_with(".theme.json") {
         Self::parse_json(content).map_err(|err| format!("invalid theme json: {err}"))
      } else {
         Ok(Self::parse_css(content))
      }
   }

   /// Parses `.theme.json` or `.theme.css`, resolving `@import`s on CSS files.
   pub fn parse_file_with_imports<F>(
      file_name: &str,
      content: &str,
      fetch: F,
   ) -> Result<Self, String>
   where
      F: FnMut(&str) -> Option<String>,
   {
      if file_name.to_ascii_lowercase().ends_with(".theme.json") {
         Self::parse_json(content).map_err(|err| format!("invalid theme json: {err}"))
      } else {
         Ok(Self::parse_css_with_imports(content, fetch))
      }
   }

   /// Layers `overlay` (such as user quick-css or a stacked theme) on top of
   /// `self`.
   #[must_use]
   pub fn merge(&self, overlay: &Self) -> Self {
      let mut out = self.clone();
      if !overlay.meta.name.is_empty() && out.meta.name.is_empty() {
         out.meta.name.clone_from(&overlay.meta.name);
      }
      if overlay.meta.mode.is_some() {
         out.meta.mode = overlay.meta.mode;
      }
      for url in &overlay.imports {
         if !out.imports.iter().any(|existing| existing == url) {
            out.imports.push(url.clone());
         }
      }
      out.properties.extend(
         overlay
            .properties
            .iter()
            .map(|(k, v)| (k.clone(), v.clone())),
      );
      out.root.extend(
         overlay
            .root
            .iter()
            .map(|(k, v)| (k.clone(), v.clone())),
      );
      out.dark.extend(
         overlay
            .dark
            .iter()
            .map(|(k, v)| (k.clone(), v.clone())),
      );
      out.light.extend(
         overlay
            .light
            .iter()
            .map(|(k, v)| (k.clone(), v.clone())),
      );
      out.containers.extend(overlay.containers.iter().cloned());
      if overlay.radius_scale.is_some() {
         out.radius_scale = overlay.radius_scale;
      }
      if overlay.font_primary.is_some() {
         out.font_primary.clone_from(&overlay.font_primary);
      }
      if overlay.font_code.is_some() {
         out.font_code.clone_from(&overlay.font_code);
      }
      out
   }

   /// Resolves variables, aliases, and control flags for Discord's current
   /// `base_mode` (overridden by `@mode` when explicitly declared).
   #[must_use]
   pub fn resolve(&self, base_mode: ThemeMode) -> ResolvedPalette {
      let mode = self.meta.mode.unwrap_or(base_mode);
      let scoped = match mode {
         ThemeMode::Dark => &self.dark,
         ThemeMode::Light => &self.light,
      };
      let mut cond_raw = self.properties.clone();
      cond_raw.extend(self.root.iter().map(|(k, v)| (k.clone(), v.clone())));
      cond_raw.extend(scoped.iter().map(|(k, v)| (k.clone(), v.clone())));
      let cond_resolved = resolve_all_vars(&cond_raw);

      let mut raw = self.properties.clone();
      for block in &self.containers {
         apply_container_block(block, &cond_resolved, mode, &mut raw);
      }
      raw.extend(self.root.iter().map(|(k, v)| (k.clone(), v.clone())));
      raw.extend(scoped.iter().map(|(k, v)| (k.clone(), v.clone())));

      let resolved_vars = resolve_all_vars(&raw);
      let radius_scale = extract_radius_scale(&resolved_vars).or(self.radius_scale);
      let font_primary = extract_font_family(
         resolved_vars
            .get("--font-primary")
            .or_else(|| resolved_vars.get("--font-display"))
            .or_else(|| resolved_vars.get("--font"))
            .map(String::as_str),
      )
      .or_else(|| self.font_primary.clone());
      let font_code = extract_font_family(
         resolved_vars
            .get("--font-code")
            .or_else(|| resolved_vars.get("--code-font"))
            .map(String::as_str),
      )
      .or_else(|| self.font_code.clone());
      let tokens = build_token_map(&resolved_vars, mode);
      let panel_style = extract_panel_style(&resolved_vars, &tokens, mode);
      let radius_scale = radius_scale.or_else(|| panel_style.map(|_| 1.25));
      ResolvedPalette {
         mode,
         tokens,
         radius_scale,
         panel_style,
         font_primary,
         font_code,
      }
   }

   /// Whether this theme produces any active override in dark or light mode.
   #[must_use]
   pub fn is_active(&self) -> bool {
      self.resolve(ThemeMode::Dark).is_active() || self.resolve(ThemeMode::Light).is_active()
   }
}

fn apply_container_block(
   block: &ContainerBlock,
   cond_resolved: &BTreeMap<String, String>,
   mode: ThemeMode,
   out: &mut BTreeMap<String, String>,
) {
   let matches = block.conditions.iter().all(|(var, expected)| {
      cond_resolved
         .get(var)
         .or_else(|| out.get(var))
         .is_some_and(|actual| actual.trim().eq_ignore_ascii_case(expected.trim()))
   });
   if !matches {
      return;
   }
   out.extend(
      block
         .body
         .properties
         .iter()
         .map(|(k, v)| (k.clone(), v.clone())),
   );
   out.extend(block.body.root.iter().map(|(k, v)| (k.clone(), v.clone())));
   let scoped = match mode {
      ThemeMode::Dark => &block.body.dark,
      ThemeMode::Light => &block.body.light,
   };
   out.extend(scoped.iter().map(|(k, v)| (k.clone(), v.clone())));
   for child in &block.body.containers {
      apply_container_block(child, cond_resolved, mode, out);
   }
}
