//! Disk storage for Sunbird's `themes/` folder and `themes.json` config.

use std::{
   fs,
   io::{
      self,
      ErrorKind,
   },
   path::Path,
};

use serde::{
   Deserialize,
   Serialize,
};

use crate::{
   css::ThemeMeta,
   spec::ThemeSpec,
};

/// Persisted theme configuration in `<sunbird-home>/themes.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeConfig {
   #[serde(default, skip_serializing_if = "Option::is_none")]
   pub active:    Option<String>,
   #[serde(default, skip_serializing_if = "Vec::is_empty")]
   pub enabled:   Vec<String>,
   #[serde(default, skip_serializing_if = "String::is_empty")]
   pub quick_css: String,
}

impl ThemeConfig {
   /// Returns enabled theme filenames in stack order (bottom to top), migrating
   /// legacy single-`active` configs automatically.
   #[must_use]
   pub fn enabled_themes(&self) -> Vec<String> {
      if !self.enabled.is_empty() {
         let mut out = Vec::with_capacity(self.enabled.len());
         for file in &self.enabled {
            if !out.iter().any(|seen| seen == file) {
               out.push(file.clone());
            }
         }
         return out;
      }
      self.active.iter().cloned().collect()
   }

   #[must_use]
   pub fn is_enabled(&self, file: &str) -> bool {
      self.enabled_themes().iter().any(|item| item == file)
   }

   /// Enables or disables `file` in the theme stack, returning whether the
   /// stack changed.
   pub fn set_enabled(&mut self, file: &str, on: bool) -> bool {
      let mut list = self.enabled_themes();
      let had = list.iter().any(|item| item == file);
      if on == had && !self.enabled.is_empty() {
         return false;
      }
      if on {
         if !had {
            list.push(file.to_owned());
         }
      } else {
         list.retain(|item| item != file);
      }
      let changed = list != self.enabled || (on && self.active.as_deref() != Some(file));
      self.enabled = list;
      self.active = self.enabled.last().cloned();
      changed
   }

   /// Moves an enabled theme by `delta` (`-1` earlier/lower, `+1` later/higher
   /// priority), returning whether the order changed.
   pub fn move_theme(&mut self, file: &str, delta: isize) -> bool {
      let mut list = self.enabled_themes();
      let Some(pos) = list.iter().position(|item| item == file) else {
         return false;
      };
      let max_idx = list.len().saturating_sub(1);
      let next = if delta < 0 {
         pos.saturating_sub(delta.unsigned_abs())
      } else {
         pos.saturating_add(delta.unsigned_abs()).min(max_idx)
      };
      if next == pos {
         return false;
      }
      let item = list.remove(pos);
      list.insert(next, item);
      self.enabled = list;
      self.active = self.enabled.last().cloned();
      true
   }

   /// Replaces the stack with a single active theme (or clears all enabled
   /// themes when `None`), preserving `quick_css`.
   pub fn set_single_active(&mut self, file: Option<String>) {
      if let Some(file) = file {
         self.enabled = vec![file.clone()];
         self.active = Some(file);
      } else {
         self.enabled.clear();
         self.active = None;
      }
   }
}

/// One installed `.theme.css` or `.theme.json` file discovered in `themes/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledTheme {
   pub file: String,
   pub meta: ThemeMeta,
}

fn strip_theme_ext(file: &str) -> Option<&str> {
   let lower = file.to_ascii_lowercase();
   if lower.ends_with(".theme.css") {
      Some(&file[..file.len() - ".theme.css".len()])
   } else if lower.ends_with(".theme.json") {
      Some(&file[..file.len() - ".theme.json".len()])
   } else {
      None
   }
}

/// Returns whether `file` is a safe single-segment theme filename.
#[must_use]
pub fn valid_theme_file(file: &str) -> bool {
   if file.is_empty()
      || file.contains(['/', '\\', ':', '\0'])
      || file.starts_with('.')
      || file.contains("..")
   {
      return false;
   }
   strip_theme_ext(file).is_some_and(|stem| !stem.is_empty())
}

fn ends_with_ci(s: &str, suffix: &str) -> bool {
   s.len() >= suffix.len()
      && s
         .get(s.len() - suffix.len()..)
         .is_some_and(|tail| tail.eq_ignore_ascii_case(suffix))
}

fn split_theme_ext(leaf: &str) -> (&str, &str) {
   for (raw_ext, target_ext) in [
      (".theme.json", ".theme.json"),
      (".theme.css", ".theme.css"),
      (".json", ".theme.json"),
      (".css", ".theme.css"),
   ] {
      if ends_with_ci(leaf, raw_ext) {
         return (&leaf[..leaf.len() - raw_ext.len()], target_ext);
      }
   }
   (leaf, ".theme.css")
}

/// Sanitizes a raw filename, URL leaf, or theme title into a safe
/// single-segment `.theme.css` or `.theme.json` filename.
#[must_use]
pub fn sanitize_theme_filename(raw: &str) -> Option<String> {
   let leaf = raw
      .split(['/', '\\'])
      .rfind(|seg| !seg.is_empty())
      .unwrap_or(raw)
      .split(['?', '#'])
      .next()
      .unwrap_or("")
      .trim();
   if leaf.is_empty() {
      return None;
   }
   let (stem, ext) = split_theme_ext(leaf);
   let mut clean_stem = String::with_capacity(stem.len());
   let mut prev_dash = false;
   for ch in stem.chars() {
      if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
         clean_stem.push(ch);
         prev_dash = false;
      } else if !prev_dash && !clean_stem.is_empty() {
         clean_stem.push('-');
         prev_dash = true;
      }
   }
   let trimmed = clean_stem.trim_matches(['.', '-']);
   if trimmed.is_empty() || trimmed.contains("..") {
      return None;
   }
   let file = format!("{trimmed}{ext}");
   valid_theme_file(&file).then_some(file)
}

/// Atomically writes `content` into a validated theme file inside `dir`,
/// guarding against path traversal and symlinks escaping `dir`.
pub fn write_contained_theme(dir: &Path, file: &str, content: &str) -> Result<(), String> {
   use std::io::Write as _;

   if !valid_theme_file(file) {
      return Err(format!("invalid theme file {file}"));
   }
   fs::create_dir_all(dir).map_err(|err| format!("creating themes dir: {err}"))?;
   let canonical_dir =
      fs::canonicalize(dir).map_err(|err| format!("reading themes dir: {err}"))?;
   let dest = canonical_dir.join(file);
   if let Ok(meta) = fs::symlink_metadata(&dest) {
      if meta.file_type().is_symlink() {
         let canonical_file =
            fs::canonicalize(&dest).map_err(|err| format!("resolving {file}: {err}"))?;
         if !canonical_file.starts_with(&canonical_dir) {
            return Err(format!("invalid theme file {file}"));
         }
      } else if !meta.is_file() {
         return Err(format!("invalid theme file {file}"));
      }
   }
   let stamp = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map_or(0, |d| d.as_nanos());
   let tmp = canonical_dir.join(format!(".{file}.{}.{stamp}.tmp", std::process::id()));
   let write_res = (|| -> io::Result<()> {
      let mut handle = fs::File::create(&tmp)?;
      handle.write_all(content.as_bytes())?;
      handle.sync_all()?;
      Ok(())
   })();
   if let Err(err) = write_res {
      let _ = fs::remove_file(&tmp);
      return Err(format!("writing {file}: {err}"));
   }
   if let Err(err) = fs::rename(&tmp, &dest) {
      let _ = fs::remove_file(&tmp);
      return Err(format!("saving {file}: {err}"));
   }
   Ok(())
}

/// Deletes a validated theme file inside `dir`, guarding against symlink
/// escapes.
pub fn delete_contained_theme(dir: &Path, file: &str) -> Result<(), String> {
   if !valid_theme_file(file) {
      return Err(format!("invalid theme file {file}"));
   }
   let canonical_dir =
      fs::canonicalize(dir).map_err(|err| format!("reading themes dir: {err}"))?;
   let canonical_file =
      fs::canonicalize(dir.join(file)).map_err(|_| format!("no theme {file}"))?;
   if !canonical_file.starts_with(&canonical_dir) || !canonical_file.is_file() {
      return Err(format!("no theme {file}"));
   }
   fs::remove_file(&canonical_file).map_err(|err| format!("deleting {file}: {err}"))
}

/// Reads a validated theme file inside `dir`, canonicalizing both `dir` and
/// the target path so symlinks cannot escape the themes directory.
pub fn read_contained_theme(dir: &Path, file: &str) -> Result<String, String> {
   if !valid_theme_file(file) {
      return Err(format!("invalid theme file {file}"));
   }
   let canonical_dir =
      fs::canonicalize(dir).map_err(|err| format!("reading themes dir: {err}"))?;
   let canonical_file =
      fs::canonicalize(dir.join(file)).map_err(|_| format!("no theme {file}"))?;
   if !canonical_file.starts_with(&canonical_dir) || !canonical_file.is_file() {
      return Err(format!("no theme {file}"));
   }
   fs::read_to_string(&canonical_file).map_err(|err| format!("reading {file}: {err}"))
}

/// Lists all valid `*.theme.css` and `*.theme.json` files in `dir`, sorted by
/// filename.
#[must_use]
pub fn list_themes(dir: &Path) -> Vec<InstalledTheme> {
   let Ok(canonical_dir) = fs::canonicalize(dir) else {
      return Vec::new();
   };
   let mut out: Vec<InstalledTheme> = fs::read_dir(&canonical_dir)
      .into_iter()
      .flatten()
      .flatten()
      .filter_map(|entry| {
         let file = entry.file_name().into_string().ok()?;
         if !valid_theme_file(&file) {
            return None;
         }
         let canonical_file = fs::canonicalize(entry.path()).ok()?;
         if !canonical_file.starts_with(&canonical_dir) || !canonical_file.is_file() {
            return None;
         }
         let stem = strip_theme_ext(&file)?.to_owned();
         let mut meta = fs::read_to_string(&canonical_file)
            .ok()
            .and_then(|raw| ThemeSpec::parse_file(&file, &raw).ok())
            .map_or_default(|spec| spec.meta);
         if meta.name.is_empty() {
            meta.name = stem;
         }
         Some(InstalledTheme { file, meta })
      })
      .collect();
   out.sort_by(|a, b| a.file.cmp(&b.file));
   out
}

/// Reads `themes.json`, returning defaults when missing or unreadable.
#[must_use]
pub fn load_config(path: &Path) -> ThemeConfig {
   match fs::read_to_string(path) {
      Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
      Err(err) if err.kind() == ErrorKind::NotFound => ThemeConfig::default(),
      Err(_) => ThemeConfig::default(),
   }
}

/// Atomically writes `themes.json` via a same-directory temp file + sync +
/// rename so a crash or concurrent launch cannot leave a truncated config.
pub fn save_config(path: &Path, config: &ThemeConfig) -> io::Result<()> {
   use std::io::Write as _;

   if let Some(parent) = path.parent() {
      fs::create_dir_all(parent)?;
   }
   let json = serde_json::to_string_pretty(config)
      .map_err(|err| io::Error::new(ErrorKind::InvalidData, err))?;
   let stamp = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map_or(0, |d| d.as_nanos());
   let tmp_name = format!(
      ".{}.{}.{stamp}.tmp",
      path.file_name()
         .and_then(|n| n.to_str())
         .unwrap_or("themes.json"),
      std::process::id(),
   );
   let tmp = path.with_file_name(tmp_name);
   let write_res = (|| -> io::Result<()> {
      let mut file = fs::File::create(&tmp)?;
      file.write_all(json.as_bytes())?;
      file.sync_all()?;
      Ok(())
   })();
   if let Err(err) = write_res {
      let _ = fs::remove_file(&tmp);
      return Err(err);
   }
   if let Err(err) = fs::rename(&tmp, path) {
      let _ = fs::remove_file(&tmp);
      return Err(err);
   }
   Ok(())
}

/// Loads and merges every enabled theme in stack order and layers `quick_css`.
///
/// Resolves `@import` rules via `fetch` and returns `None` when nothing
/// produces active overrides or `@import` targets.
pub fn load_active_stack_with_imports<F>(
   themes_dir: &Path,
   config: &ThemeConfig,
   mut fetch: F,
) -> Option<ThemeSpec>
where
   F: FnMut(&str) -> Option<String>,
{
   let mut combined: Option<ThemeSpec> = None;
   for file in config.enabled_themes() {
      let Ok(raw) = read_contained_theme(themes_dir, &file) else {
         continue;
      };
      let Ok(spec) = ThemeSpec::parse_file_with_imports(&file, &raw, &mut fetch) else {
         continue;
      };
      combined = Some(match combined {
         Some(acc) => acc.merge(&spec),
         None => spec,
      });
   }
   let quick = (!config.quick_css.trim().is_empty())
      .then(|| ThemeSpec::parse_css_with_imports(&config.quick_css, &mut fetch));
   let merged = match (combined, quick) {
      (Some(base), Some(quick)) => base.merge(&quick),
      (Some(base), None) => base,
      (None, Some(quick)) => quick,
      (None, None) => return None,
   };
   (merged.is_active() || !merged.imports.is_empty()).then_some(merged)
}

/// Loads all enabled themes from `themes_dir` and layers `config.quick_css` on
/// top if non-empty, resolving `@import` rules via `fetch`. Returns `None`
/// when nothing produces active overrides.
pub fn load_active_spec_with_imports<F>(
   themes_dir: &Path,
   config: &ThemeConfig,
   fetch: F,
) -> Option<ThemeSpec>
where
   F: FnMut(&str) -> Option<String>,
{
   load_active_stack_with_imports(themes_dir, config, fetch).filter(ThemeSpec::is_active)
}

/// Loads the active themes from `themes_dir` and layers `config.quick_css` on
/// top if non-empty. Returns `None` when neither produces any active overrides.
#[must_use]
pub fn load_active_spec(themes_dir: &Path, config: &ThemeConfig) -> Option<ThemeSpec> {
   load_active_spec_with_imports(themes_dir, config, |_| None)
}

#[cfg(test)]
mod tests {
   use std::time::{
      SystemTime,
      UNIX_EPOCH,
   };

   use super::*;
   use crate::{
      color::{
         Color,
         parse_css_color,
      },
      css::ThemeMode,
   };

   fn temp_dir(tag: &str) -> std::path::PathBuf {
      let stamp = SystemTime::now()
         .duration_since(UNIX_EPOCH)
         .expect("clock")
         .as_nanos();
      let dir = std::env::temp_dir().join(format!(
         "phoenix-themes-{tag}-{}-{stamp}",
         std::process::id()
      ));
      fs::create_dir_all(&dir).expect("mkdir");
      dir
   }

   #[test]
   fn parses_css_colors_and_wcag_contrast() {
      assert_eq!(parse_css_color("#f0a"), Some(Color::rgb(0xff, 0x00, 0xaa)));
      assert_eq!(
         parse_css_color("#f0a8"),
         Some(Color::rgba(0xff, 0x00, 0xaa, 0x88))
      );
      assert_eq!(
         parse_css_color("#1e1e2e"),
         Some(Color::rgb(0x1e, 0x1e, 0x2e))
      );
      assert_eq!(
         parse_css_color("rgb(30 30 46 / 50%)"),
         Some(Color::rgba(30, 30, 46, 128))
      );
      assert_eq!(
         parse_css_color("rgba(122, 162, 247, 0.5)"),
         Some(Color::rgba(122, 162, 247, 128))
      );
      assert_eq!(parse_css_color("transparent"), Some(Color::TRANSPARENT));
      let hsl = parse_css_color("hsl(240deg, 100%, 50%)").expect("hsl");
      assert_eq!(hsl, Color::rgb(0, 0, 255));
      assert_eq!(Color::rgb(20, 20, 30).readable_foreground(), Color::WHITE);
      assert_eq!(
         Color::rgb(245, 240, 120).readable_foreground(),
         Color::DARK_INK
      );
   }

   #[test]
   fn resolves_scoped_vars_cycles_and_direct_precedence() {
      let css = r"
         /**
          * @name Catppuccin Dual
          * @author Sunbird
          * @version 1.0.0
          * @description Adaptive dark and light palette
          */
         :root {
            --accent-base: #cba6f7;
            --accent-color: var(--accent-base);
            --cycle-a: var(--cycle-b, #112233);
            --cycle-b: var(--cycle-a);
            --radius-scale: 125%;
         }
         .theme-dark {
            --bg-primary: #1e1e2e;
            --background-base-low: #191928 !important;
         }
         .theme-light {
            --bg-primary: #eff1f5;
            --accent-color: var(--missing, #8839ef);
         }
      ";

      let spec = ThemeSpec::parse_css(css);
      assert_eq!(spec.meta.name, "Catppuccin Dual");
      assert_eq!(spec.meta.author.as_deref(), Some("Sunbird"));
      assert_eq!(spec.meta.version.as_deref(), Some("1.0.0"));
      assert_eq!(spec.radius_scale, Some(1.25));

      // Direct `--background-base-low` beats derived `--bg-primary`.
      let dark = spec.resolve(ThemeMode::Dark);
      assert_eq!(dark.mode, ThemeMode::Dark);
      assert_eq!(
         dark.tokens.get("background-base-low"),
         Some(&Color::rgb(0x19, 0x19, 0x28))
      );
      assert_eq!(
         dark.tokens.get("background-brand"),
         Some(&Color::rgb(0xcb, 0xa6, 0xf7))
      );
      // Light mode uses `.theme-light` + fallback `var()`.
      let light = spec.resolve(ThemeMode::Light);
      assert_eq!(light.mode, ThemeMode::Light);
      assert_eq!(
         light.tokens.get("background-base-low"),
         Some(&Color::rgb(0xef, 0xf1, 0xf5))
      );
      assert_eq!(
         light.tokens.get("background-brand"),
         Some(&Color::rgb(0x88, 0x39, 0xef))
      );
      // Light mode derives darker secondary than primary; dark mode derives
      // darker secondary than primary too, while elevated moves opposite.
      let dark_elev = dark.tokens["background-surface-high"].to_hsla().l;
      let dark_prim = Color::rgb(0x1e, 0x1e, 0x2e).to_hsla().l;
      assert!(dark_elev > dark_prim);
      let light_elev = light.tokens["background-surface-high"].to_hsla().l;
      let light_prim = light.tokens["background-base-low"].to_hsla().l;
      assert!(light_elev < light_prim);
   }

   #[test]
   fn parses_json_manifest_and_quick_css_merge() {
      let json = r##"{
         "name": "Midnight JSON",
         "author": "coco",
         "mode": "dark",
         "tokens": {
            "bg-primary": "#141825",
            "accent-color": "#7289da"
         }
      }"##;
      let base = ThemeSpec::parse_json(json).expect("manifest");
      let quick = ThemeSpec::parse_css("--text-brand: #ff79c6;");
      let merged = base.merge(&quick);
      let resolved = merged.resolve(ThemeMode::Light);
      // Explicit `mode: "dark"` overrides Discord's light base mode.
      assert_eq!(resolved.mode, ThemeMode::Dark);
      assert_eq!(
         resolved.tokens.get("background-base-low"),
         Some(&Color::rgb(0x14, 0x18, 0x25))
      );
      assert_eq!(
         resolved.tokens.get("text-brand"),
         Some(&Color::rgb(0xff, 0x79, 0xc6))
      );
   }

   #[test]
   fn validates_filenames_and_persists_store() {
      assert!(valid_theme_file("dracula.theme.css"));
      assert!(valid_theme_file("nord.theme.json"));
      assert!(!valid_theme_file(".theme.css"));
      assert!(!valid_theme_file("../escape.theme.css"));
      assert!(!valid_theme_file("sub/a.theme.css"));
      assert!(!valid_theme_file("plain.css"));

      let dir = temp_dir("store");
      let themes_dir = dir.join("themes");
      fs::create_dir_all(&themes_dir).expect("mkdir themes");
      fs::write(
         themes_dir.join("dracula.theme.css"),
         "/* @name Dracula */\n:root { --bg-primary: #282a36; }",
      )
      .expect("write css");
      fs::write(themes_dir.join("ignored.txt"), "nope").expect("write txt");

      let listed = list_themes(&themes_dir);
      assert_eq!(listed.len(), 1);
      assert_eq!(listed[0].file, "dracula.theme.css");
      assert_eq!(listed[0].meta.name, "Dracula");

      let cfg_path = dir.join("themes.json");
      let mut cfg = ThemeConfig {
         active:    Some("dracula.theme.css".to_owned()),
         enabled:   Vec::new(),
         quick_css: "--accent-color: #bd93f9;".to_owned(),
      };
      save_config(&cfg_path, &cfg).expect("save");
      let loaded = load_config(&cfg_path);
      assert_eq!(loaded, cfg);

      let spec = load_active_spec(&themes_dir, &loaded).expect("active spec");
      let palette = spec.resolve(ThemeMode::Dark);
      assert_eq!(
         palette.tokens.get("background-base-low"),
         Some(&Color::rgb(0x28, 0x2a, 0x36))
      );
      assert_eq!(
         palette.tokens.get("background-brand"),
         Some(&Color::rgb(0xbd, 0x93, 0xf9))
      );

      cfg.active = None;
      cfg.quick_css.clear();
      assert!(load_active_spec(&themes_dir, &cfg).is_none());

      let _ = fs::remove_dir_all(&dir);
   }

   #[test]
   fn handles_light_hierarchy_css_edge_cases_and_fanout_budget() {
      use std::fmt::Write as _;

      // Light mode: secondary and tertiary must darken, never wash out to white.
      let light_only = ThemeSpec::parse_css(":root { --bg-primary: #eff1f5; --accent: red; }");
      let light = light_only.resolve(ThemeMode::Light);
      let l_primary = light.tokens["background-base-low"].to_hsla().l;
      let l_secondary = light.tokens["background-base-lower"].to_hsla().l;
      let l_tertiary = light.tokens["background-base-lowest"].to_hsla().l;
      assert!(l_secondary < l_primary);
      assert!(l_tertiary < l_secondary);
      assert_eq!(
         light.tokens.get("background-brand"),
         Some(&Color::rgb(255, 0, 0))
      );

      // Selector lists, media queries, component exclusion, VAR(), quoted !important.
      let css = r#"
         :root, .theme-light {
            --base: white;
            --bg-primary: VAR(--base);
            --quoted-var: "Not !important Value";
         }
         .sidebar {
            --bg-primary: #ff0000;
         }
         @media (prefers-color-scheme: light) {
            :root { --accent-color: blue; }
         }
         @media (prefers-color-scheme: dark) {
            :root { --accent-color: lime; }
         }
      "#;
      let spec = ThemeSpec::parse_css(css);
      let dark = spec.resolve(ThemeMode::Dark);
      assert_eq!(dark.tokens["background-base-low"], Color::WHITE);
      assert_eq!(dark.tokens["background-brand"], Color::rgb(0, 255, 0));
      assert_eq!(
         spec.root.get("--quoted-var").map(String::as_str),
         Some("\"Not !important Value\"")
      );
      let light2 = spec.resolve(ThemeMode::Light);
      assert_eq!(light2.tokens["background-brand"], Color::rgb(0, 0, 255));

      // Exponential 4-way fan-out chain of depth 10 must finish instantaneously.
      let mut fanout = String::from(":root {\n--v0: #112233;\n");
      for i in 1..=10 {
         let prev = i - 1;
         let _ = writeln!(
            fanout,
            "--v{i}: var(--v{prev}) var(--v{prev}) var(--v{prev}) var(--v{prev});"
         );
      }
      fanout.push_str("--bg-primary: var(--v0);\n}");
      let start = std::time::Instant::now();
      let resolved = ThemeSpec::parse_css(&fanout).resolve(ThemeMode::Dark);
      assert!(start.elapsed().as_millis() < 500);
      assert_eq!(
         resolved.tokens.get("background-base-low"),
         Some(&Color::rgb(0x11, 0x22, 0x33))
      );

      // Optional manifest name + case-insensitive theme filenames.
      let nameless = ThemeSpec::parse_json(r##"{"tokens":{"bg-primary":"#101010"}}"##)
         .expect("nameless json");
      assert_eq!(nameless.meta.name, "");
      assert!(valid_theme_file("UPPER.THEME.CSS"));
      assert!(valid_theme_file("UPPER.THEME.JSON"));

      // `@import` and `@charset` before and between blocks must not drop rules.
      let import_css = r#"
         @charset "utf-8";
         @import url("https://example.com/base.css");
         :root { --bg-primary: #112233; }
         @import url("https://example.com/extra.css");
         .theme-dark { --accent: #445566; }
      "#;
      let imported = ThemeSpec::parse_css(import_css).resolve(ThemeMode::Dark);
      assert_eq!(
         imported.tokens.get("background-base-low"),
         Some(&Color::rgb(0x11, 0x22, 0x33))
      );
      assert_eq!(
         imported.tokens.get("background-brand"),
         Some(&Color::rgb(0x44, 0x55, 0x66))
      );

      // Deeply nested valid `@media` blocks must terminate quickly (depth cap).
      let mut nested = String::new();
      for _ in 0..2000 {
         nested.push_str("@media (prefers-color-scheme: dark) { ");
      }
      nested.push_str(":root { --bg-primary: #123456; }");
      for _ in 0..2000 {
         nested.push_str(" }");
      }
      let t0 = std::time::Instant::now();
      let _ = ThemeSpec::parse_css(&nested);
      assert!(t0.elapsed().as_millis() < 200);
   }

   #[test]
   fn resolves_imports_cascade_cycles_and_betterdiscord_meta() {
      let main_css = r#"
         /**
          * @name Midnight BD
          * @author refact0r
          * @version 2.1.0
          * @description A dark customizable theme.
          * @source https://github.com/refact0r/midnight-discord
          * @website https://refact0r.dev
          * @invite abc123
          * @donate https://ko-fi.com/refact0r
          * @authorId 123456789
          * @updateUrl https://example.com/midnight.theme.css
          */
         @import url("https://example.com/base.css");
         @import "https://example.com/cycle-a.css";
         :root, .theme-amoled {
            --bg-primary: #0f111a;
            --font-primary: "Inter", "gg sans", sans-serif;
            --font-code: 'JetBrains Mono', monospace;
         }
      "#;

      let spec = ThemeSpec::parse_css_with_imports(main_css, |url| {
         match url {
            "https://example.com/base.css" => {
               Some(
                  ":root { --bg-primary: #222222; --accent-color: #82aaff; --online-color: #23a55a; }"
                     .to_owned(),
               )
            },
            "https://example.com/cycle-a.css" => {
               Some("@import url(\"https://example.com/cycle-b.css\");\n:root { --text-1: #eef1f8; }".to_owned())
            },
            "https://example.com/cycle-b.css" => {
               Some("@import url(\"https://example.com/cycle-a.css\");".to_owned())
            },
            _ => None,
         }
      });

      assert_eq!(spec.meta.name, "Midnight BD");
      assert_eq!(
         spec.meta.website.as_deref(),
         Some("https://refact0r.dev")
      );
      assert_eq!(
         spec.meta.source.as_deref(),
         Some("https://github.com/refact0r/midnight-discord")
      );
      assert_eq!(spec.meta.invite.as_deref(), Some("abc123"));
      assert_eq!(spec.meta.author_id.as_deref(), Some("123456789"));
      assert_eq!(
         spec.meta.update_url.as_deref(),
         Some("https://example.com/midnight.theme.css")
      );
      assert!(spec.imports.contains(&"https://example.com/base.css".to_owned()));

      let palette = spec.resolve(ThemeMode::Dark);
      // Child rule `--bg-primary: #0f111a` overrides imported `#222222`.
      assert_eq!(
         palette.tokens.get("background-base-low"),
         Some(&Color::rgb(0x0f, 0x11, 0x1a))
      );
      // Imported accent & status tokens still apply.
      assert_eq!(
         palette.tokens.get("background-brand"),
         Some(&Color::rgb(0x82, 0xaa, 0xff))
      );
      assert_eq!(
         palette.tokens.get("status-positive"),
         Some(&Color::rgb(0x23, 0xa5, 0x5a))
      );
      assert_eq!(
         palette.tokens.get("text-default"),
         Some(&Color::rgb(0xee, 0xf1, 0xf8))
      );
      assert_eq!(palette.font_primary.as_deref(), Some("Inter"));
      assert_eq!(palette.font_code.as_deref(), Some("JetBrains Mono"));
   }

   #[test]
   fn parses_modern_css_color_functions_and_calc() {
      let calc_hsl = parse_css_color("hsl(calc(120deg * 2), calc(50% + 50%), 50%)").expect("hsl");
      assert_eq!(calc_hsl, Color::rgb(0, 0, 255));

      let oklab = parse_css_color("oklab(0.627955 0.224863 0.125846)").expect("oklab");
      assert!(oklab.r > 240 && oklab.g < 20 && oklab.b < 20);

      let oklch = parse_css_color("oklch(65% 0.2 145deg / 50%)").expect("oklch");
      assert_eq!(oklch.a, 128);
      assert!(oklch.g > oklch.r && oklch.g > oklch.b);

      let mixed = parse_css_color("color-mix(in srgb, #ff0000 25%, #0000ff)").expect("mix");
      assert_eq!(mixed, Color::rgb(64, 0, 191));
   }

   #[test]
   fn stacks_multiple_themes_and_manages_contained_files() {
      assert_eq!(
         sanitize_theme_filename("https://example.com/Midnight Theme.css?raw=1"),
         Some("Midnight-Theme.theme.css".to_owned())
      );
      assert_eq!(
         sanitize_theme_filename("../../evil.theme.css"),
         Some("evil.theme.css".to_owned())
      );
      assert_eq!(sanitize_theme_filename("..."), None);

      let dir = temp_dir("stack");
      let themes_dir = dir.join("themes");
      write_contained_theme(
         &themes_dir,
         "base.theme.css",
         ":root { --bg-primary: #111111; --accent-color: #ff0000; }",
      )
      .expect("write base");
      write_contained_theme(
         &themes_dir,
         "overlay.theme.css",
         ":root { --accent-color: #00ff00; }",
      )
      .expect("write overlay");

      let mut cfg = ThemeConfig {
         active:    Some("base.theme.css".to_owned()),
         enabled:   Vec::new(),
         quick_css: String::new(),
      };
      assert!(cfg.set_enabled("overlay.theme.css", true));
      assert_eq!(
         cfg.enabled_themes(),
         vec!["base.theme.css".to_owned(), "overlay.theme.css".to_owned()]
      );

      let stacked = load_active_spec(&themes_dir, &cfg)
         .expect("stacked")
         .resolve(ThemeMode::Dark);
      assert_eq!(
         stacked.tokens.get("background-base-low"),
         Some(&Color::rgb(0x11, 0x11, 0x11))
      );
      assert_eq!(
         stacked.tokens.get("background-brand"),
         Some(&Color::rgb(0x00, 0xff, 0x00))
      );

      // Reorder so base sits on top of overlay.
      assert!(cfg.move_theme("base.theme.css", 1));
      let reordered = load_active_spec(&themes_dir, &cfg)
         .expect("reordered")
         .resolve(ThemeMode::Dark);
      assert_eq!(
         reordered.tokens.get("background-brand"),
         Some(&Color::rgb(0xff, 0x00, 0x00))
      );

      delete_contained_theme(&themes_dir, "overlay.theme.css").expect("delete");
      assert_eq!(list_themes(&themes_dir).len(), 1);
      let _ = fs::remove_dir_all(&dir);
   }

   #[test]
   fn parses_midnight_container_queries_canaries_and_gradients() {
      let mixed = parse_css_color("color-mix(in hsl, #66c2d9, transparent 90%)").expect("mix");
      assert_eq!(mixed, Color::rgba(0x66, 0xc2, 0xd9, 26));

      let grad = parse_css_color(
         "linear-gradient(to right, color-mix(in hsl, #66c2d9, transparent 90%) 40%, transparent)",
      )
      .expect("gradient");
      assert_eq!(grad, Color::rgba(0x66, 0xc2, 0xd9, 26));

      let midnight = r"
         @property --colors { syntax: 'off | on'; inherits: false; initial-value: on; }
         :root {
            --gap: 12px;
            --border-thickness: 1px;
            --bg-1: hsla(220, 15%, 20%, 1);
            --bg-2: hsla(220, 15%, 16%, 1);
            --bg-3: hsla(220, 15%, 13%, 1);
            --bg-4: hsla(220, 15%, 10%, 1);
            --text-3: hsl(220, 20%, 60%);
            --text-4: hsl(220, 15%, 40%);
            --text-5: hsl(220, 15%, 25%);
            --accent-2: #66c2d9;
            --mention: linear-gradient(to right, color-mix(in hsl, var(--accent-2), transparent 90%) 40%, transparent);
            --colors: on;
         }
         @container root style(--colors: on) {
            body,
            .theme-dark:not(.custom-user-profile-theme),
            .theme-light:not(.custom-user-profile-theme) {
               --background-base-low: var(--bg-4);
               --background-base-lower: var(--bg-4);
               --background-base-lowest: var(--bg-4);
               --background-surface-high: var(--bg-3);
               --background-brand: var(--accent-2);
               --text-default: var(--text-3);
               --text-muted: var(--text-5);
               --channels-default: var(--text-4);
               --mention-background: color-mix(in hsl, var(--accent-2), transparent 90%);
               --message-mentioned-background-default: var(--mention);
               --input-border-active: var(--accent-2);
               --chat-background: yellow;
               --chat-border: lime;
               --embed-background: magenta;
               --spoiler-hidden-background: yellow;
               --switch-background-active: lime;
               --chip-gray-dark-background: red;
               --chip-gray-dark-text: yellow;
               --chip-gray-light-background: lime;
               --chip-gray-light-text: blue;
               --chip-gray-medium-background: magenta;
            }
         }
      ";
      let spec = ThemeSpec::parse_css(midnight);
      let pal = spec.resolve(ThemeMode::Dark);
      let bg4 = parse_css_color("hsla(220, 15%, 10%, 1)").expect("bg4");
      let bg3 = parse_css_color("hsla(220, 15%, 13%, 1)").expect("bg3");
      assert_eq!(pal.tokens.get("background-base-low"), Some(&bg4));
      assert_eq!(pal.tokens.get("background-base-lowest"), Some(&bg4));
      assert_eq!(pal.tokens.get("background-surface-high"), Some(&bg3));
      assert_eq!(
         pal.tokens.get("background-brand"),
         Some(&Color::rgb(0x66, 0xc2, 0xd9))
      );
      assert_eq!(
         pal.tokens.get("mention-background"),
         Some(&Color::rgba(0x66, 0xc2, 0xd9, 26))
      );
      assert_eq!(
         pal.tokens.get("message-mentioned-background-default"),
         Some(&Color::rgba(0x66, 0xc2, 0xd9, 26))
      );
      assert!(pal.tokens["text-default"].contrast_ratio(bg4) >= 5.4);
      assert!(pal.tokens["channels-default"].contrast_ratio(bg4) >= 3.9);
      assert!(pal.tokens["text-muted"].contrast_ratio(bg4) >= 2.7);
      let panel = pal.panel_style.expect("panel style");
      assert!((panel.gap - 12.0).abs() < 0.01);
      assert!((panel.border_width - 1.0).abs() < 0.01);
      assert_eq!(panel.panel_color, bg4);
      assert!(!pal.tokens.contains_key("chat-background"));
      assert!(!pal.tokens.contains_key("embed-background"));
      assert!(!pal.tokens.contains_key("switch-background-active"));

      // Turning `--colors` off disables the `@container` block, while standalone
      // `--bg-4..--bg-1` preserves dark-to-light order and small QuickCSS red still applies.
      let off_overlay = ThemeSpec::parse_css(":root { --colors: off; --background-brand: red; }");
      let off_pal = spec.merge(&off_overlay).resolve(ThemeMode::Dark);
      assert_eq!(off_pal.tokens.get("background-base-low"), Some(&bg4));
      assert_eq!(off_pal.tokens.get("background-base-lower"), Some(&bg3));
      assert_eq!(
         off_pal.tokens.get("background-brand"),
         Some(&Color::rgb(0xff, 0x00, 0x00))
      );
      assert_eq!(
         off_pal.tokens.get("mention-background"),
         Some(&Color::rgba(0x66, 0xc2, 0xd9, 52))
      );
      assert!(!off_pal.tokens.contains_key("input-border-active"));
   }
}
