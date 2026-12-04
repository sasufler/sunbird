//! High-level `.theme.css` palette aliases expanded into Discord Mana semantic
//! token families, aware of dark vs light lightness direction and WCAG contrast.

use std::collections::BTreeMap;

use crate::{
   color::{
      Color,
      parse_css_color,
   },
   css::ThemeMode,
};

/// Non-color control variables that must never be passed as Mana color tokens.
pub(crate) fn is_control_var(name: &str) -> bool {
   matches!(
      name,
      "--radius-scale"
         | "--font-primary"
         | "--font-display"
         | "--font-code"
         | "--font-headline"
         | "--font"
         | "--code-font"
         | "--gap"
         | "--border-thickness"
         | "--radius-lg"
         | "--sunbird-panel-gap"
         | "--sunbird-panel-radius"
         | "--sunbird-panel-border"
   )
}

/// High-level shorthand aliases that expand to semantic families rather than
/// naming a Mana token directly.
fn is_alias_only(name: &str) -> bool {
   matches!(
      name,
      "--bg-1"
         | "--bg-2"
         | "--bg-3"
         | "--bg-4"
         | "--bg-tertiary"
         | "--bg-secondary"
         | "--bg-primary"
         | "--bg-elevated"
         | "--bg-floating"
         | "--bg-overlay-app-frame"
         | "--bg-overlay-chat"
         | "--bg-overlay-2"
         | "--bg-overlay-3"
         | "--bg-overlay-4"
         | "--primary-600"
         | "--primary-630"
         | "--primary-660"
         | "--primary-700"
         | "--primary-800"
         | "--accent-color"
         | "--accent"
         | "--accent-1"
         | "--accent-2"
         | "--accent-3"
         | "--accent-4"
         | "--accent-5"
         | "--accent-new"
         | "--main-color"
         | "--hover-color"
         | "--blurple"
         | "--discord-blurple"
         | "--ui-border-color"
         | "--border"
         | "--border-light"
         | "--border-hover"
         | "--button-border"
         | "--hover"
         | "--active"
         | "--active-2"
         | "--message-hover"
         | "--mention"
         | "--mention-hover"
         | "--reply"
         | "--reply-hover"
         | "--text-0"
         | "--text-1"
         | "--text-2"
         | "--text-3"
         | "--text-4"
         | "--text-5"
         | "--online"
         | "--idle"
         | "--dnd"
         | "--offline"
         | "--streaming"
         | "--online-color"
         | "--idle-color"
         | "--dnd-color"
         | "--offline-color"
         | "--white"
         | "--white-500"
   )
}

fn pick(vars: &BTreeMap<String, String>, keys: &[&str]) -> Option<Color> {
   keys.iter().find_map(|key| parse_css_color(vars.get(*key)?))
}

fn expand_surfaces(
   vars: &BTreeMap<String, String>,
   mode: ThemeMode,
   tokens: &mut BTreeMap<String, Color>,
) {
   let tertiary = pick(vars, &[
      "--bg-tertiary",
      "--background-tertiary",
      "--background-base-lowest",
      "--bg-base-tertiary",
      "--bg-overlay-app-frame",
      "--primary-700",
      "--primary-800",
      "--bg-4",
   ]);
   let secondary = pick(vars, &[
      "--bg-secondary",
      "--background-secondary",
      "--background-base-lower",
      "--bg-base-secondary",
      "--bg-overlay-2",
      "--primary-630",
      "--primary-660",
      "--bg-3",
   ]);
   let primary = pick(vars, &[
      "--bg-primary",
      "--background-primary",
      "--background-base-low",
      "--bg-base-primary",
      "--bg-overlay-chat",
      "--primary-600",
      "--bg-4",
      "--bg-3",
   ]);
   let elevated = pick(vars, &[
      "--bg-elevated",
      "--bg-floating",
      "--background-floating",
      "--background-modifier-hover",
      "--bg-overlay-3",
      "--bg-overlay-4",
      "--bg-2",
      "--bg-1",
   ]);

   let chat_input = pick(vars, &["--channeltextarea-background"]);
   if let Some(base) = primary.or(secondary).or(tertiary).or(elevated) {
      expand_surface_hierarchy(base, primary, secondary, tertiary, elevated, chat_input, mode, tokens);
   } else if let Some(chat_input) = chat_input {
      tokens.insert("chat-input-container-background".to_owned(), chat_input);
      tokens.insert("channeltextarea-background".to_owned(), chat_input);
   }

   for (srcs, dsts) in [
      (&["--hover"][..], &["background-mod-subtle", "background-modifier-hover"][..]),
      (&["--active"], &["background-mod-normal", "background-modifier-active", "background-modifier-selected"]),
      (&["--background-accent"], &["background-accent"]),
      (&["--background-message-hover", "--message-hover"], &["background-message-hover", "message-background-hover"]),
      (&["--background-mentioned", "--mention"], &["background-mentioned", "message-mentioned-background-default"]),
      (&["--background-mentioned-hover", "--mention-hover"], &["background-mentioned-hover", "message-mentioned-background-hover"]),
      (&["--reply"], &["message-highlight-background-default"]),
      (&["--reply-hover"], &["message-highlight-background-hover"]),
   ] {
      if let Some(c) = pick(vars, srcs) {
         for dst in dsts {
            tokens.insert((*dst).to_owned(), c);
         }
      }
   }
}

#[expect(
   clippy::too_many_arguments,
   reason = "surface scale helper shares caller's resolved base layers"
)]
fn expand_surface_hierarchy(
   base: Color,
   primary: Option<Color>,
   secondary: Option<Color>,
   tertiary: Option<Color>,
   elevated: Option<Color>,
   chat_input: Option<Color>,
   mode: ThemeMode,
   tokens: &mut BTreeMap<String, Color>,
) {
   let step = match mode {
      ThemeMode::Dark => 1.0_f32,
      ThemeMode::Light => -1.0_f32,
   };
   let primary = primary.unwrap_or(base);
   let secondary = secondary.unwrap_or_else(|| primary.shift_lightness(-0.03));
   let tertiary = tertiary.unwrap_or_else(|| secondary.shift_lightness(-0.03));
   let elevated = elevated.unwrap_or_else(|| primary.shift_lightness(0.05 * step));
   let highest = elevated.shift_lightness(0.04 * step);
   let hover = primary.shift_lightness(0.04 * step);
   let active = primary.shift_lightness(0.07 * step);
   let subtle = primary.mix(elevated, 0.55);

   for (name, color) in [
      ("background-base-lowest", tertiary),
      ("bg-base-tertiary", tertiary),
      ("background-tertiary", tertiary),
      ("background-base-lower", secondary),
      ("bg-base-secondary", secondary),
      ("background-secondary", secondary),
      ("background-secondary-alt", tertiary.mix(secondary, 0.5)),
      ("background-base-low", primary),
      ("bg-base-primary", primary),
      ("background-primary", primary),
      ("chat-background-default", primary),
      ("home-background", primary),
      ("background-surface-high", elevated),
      ("background-surface-higher", highest),
      (
         "background-surface-highest",
         highest.shift_lightness(0.03 * step),
      ),
      ("background-floating", elevated),
      ("bg-surface-overlay", elevated),
      ("bg-surface-raised", elevated),
      ("card-background-default", secondary),
      ("card-primary-bg", secondary),
      ("card-secondary-bg", tertiary),
      ("modal-background", primary),
      ("modal-footer-background", secondary),
      ("input-background-default", tertiary.mix(secondary, 0.5)),
      ("background-mod-subtle", subtle.with_alpha(128)),
      ("background-mod-normal", hover.with_alpha(170)),
      ("background-mod-strong", active.with_alpha(200)),
      ("background-modifier-hover", hover.with_alpha(128)),
      ("background-modifier-active", active.with_alpha(165)),
      ("background-modifier-selected", active.with_alpha(180)),
      ("scrollbar-auto-thumb", elevated),
      ("scrollbar-thin-thumb", elevated),
      ("scrollbar-auto-track", tertiary),
   ] {
      tokens.insert(name.to_owned(), color);
   }

   let chat_input = chat_input.unwrap_or_else(|| primary.mix(elevated, 0.65));
   tokens.insert("chat-input-container-background".to_owned(), chat_input);
   tokens.insert("channeltextarea-background".to_owned(), chat_input);
}

fn expand_accent(vars: &BTreeMap<String, String>, tokens: &mut BTreeMap<String, Color>) {
   let Some(accent) = pick(vars, &[
      "--accent-color",
      "--accent",
      "--main-color",
      "--brand-experiment",
      "--brand-experiment-500",
      "--brand-500",
      "--blurple",
      "--discord-blurple",
      "--accent-2",
      "--accent-3",
      "--accent-1",
      "--accent-4",
      "--accent-5",
   ]) else {
      return;
   };
   let dir = if accent.to_hsla().l > 0.55 { -1.0 } else { 1.0 };
   let hover = pick(vars, &["--hover-color", "--brand-experiment-560"])
      .unwrap_or_else(|| accent.shift_lightness(0.06 * dir));
   let active = pick(vars, &["--brand-experiment-600"])
      .unwrap_or_else(|| accent.shift_lightness(0.11 * dir));
   let on_accent = accent.readable_foreground();
   let mention_bg = accent.with_alpha(52);

   for (name, color) in [
      ("background-brand", accent),
      ("brand-500", accent),
      ("brand-560", hover),
      ("brand-600", active),
      ("button-filled-brand-background", accent),
      ("button-filled-brand-background-hover", hover),
      ("button-filled-brand-background-active", active),
      ("button-filled-brand-text", on_accent),
      ("control-primary-background-default", accent),
      ("control-primary-background-hover", hover),
      ("control-primary-background-active", active),
      ("control-primary-text-default", on_accent),
      ("text-brand", accent),
      ("icon-brand", accent),
      ("text-link", accent),
      ("mention-foreground", accent),
      ("mention-background", mention_bg),
      ("focus-primary", accent),
   ] {
      tokens.insert(name.to_owned(), color);
   }
}

fn expand_text_and_borders(
   vars: &BTreeMap<String, String>,
   mode: ThemeMode,
   tokens: &mut BTreeMap<String, Color>,
) {
   if let Some(normal) = pick(vars, &[
      "--text-normal",
      "--text-default",
      "--text-primary",
      "--text-3",
      "--text-2",
      "--text-1",
   ]) {
      let strong = pick(vars, &["--header-primary", "--text-2", "--text-1"]).unwrap_or_else(|| {
         match mode {
            ThemeMode::Dark => normal.shift_lightness(0.06),
            ThemeMode::Light => normal.shift_lightness(-0.06),
         }
      });
      for (name, color) in [
         ("text-default", normal),
         ("text-normal", normal),
         ("text-strong", strong),
         ("header-primary", strong),
         ("interactive-text-default", normal),
         ("interactive-normal", normal),
         ("interactive-text-active", strong),
         ("interactive-active", strong),
         ("icon-default", normal),
         ("icon-strong", strong),
      ] {
         tokens.insert(name.to_owned(), color);
      }

      // Discord's dark table keeps these white over surfaces themes recolor.
      if mode == ThemeMode::Light || normal.to_hsla().l < 0.5 {
         for (name, color) in [
            ("control-secondary-text-default", normal),
            ("control-secondary-text-hover", strong),
            ("control-secondary-text-active", strong),
            ("control-secondary-icon-default", normal),
            ("control-secondary-icon-hover", strong),
            ("control-secondary-icon-active", strong),
            ("button-outline-primary-text", normal),
            ("control-icon-only-icon-hover", strong),
            ("control-icon-only-icon-active", strong),
            ("interactive-text-hover", strong),
            ("interactive-hover", strong),
            ("interactive-icon-hover", strong),
            ("interactive-icon-active", strong),
            ("tab-label-text-focused", strong),
            ("redesign-channel-name-text", strong),
            ("badge-secondary-text", normal),
            ("badge-common-text", normal),
         ] {
            tokens.insert(name.to_owned(), color);
         }
      }
   }

   if let Some(muted) = pick(vars, &[
      "--text-muted",
      "--text-secondary",
      "--header-secondary",
      "--channels-default",
      "--interactive-muted",
      "--text-5",
      "--text-4",
      "--text-3",
   ]) {
      let subtle = match mode {
         ThemeMode::Dark => muted.shift_lightness(-0.05),
         ThemeMode::Light => muted.shift_lightness(0.05),
      };
      for (name, color) in [
         ("text-muted", muted),
         ("text-subtle", subtle),
         ("header-secondary", muted),
         ("channels-default", muted),
         ("channel-icon", muted),
         ("interactive-text-muted", muted),
         ("interactive-muted", muted),
         ("icon-muted", muted),
         ("icon-subtle", subtle),
         ("input-placeholder-text-default", muted),
      ] {
         tokens.insert(name.to_owned(), color);
      }
   }

   expand_borders(vars, mode, tokens);
}

fn expand_borders(
   vars: &BTreeMap<String, String>,
   mode: ThemeMode,
   tokens: &mut BTreeMap<String, Color>,
) {
   if let Some(border) = pick(vars, &[
      "--ui-border-color",
      "--background-modifier-accent",
      "--border-subtle",
      "--border-normal",
      "--border",
      "--border-light",
   ]) {
      let strong = match mode {
         ThemeMode::Dark => border.shift_lightness(0.08),
         ThemeMode::Light => border.shift_lightness(-0.08),
      };
      let faint = border.with_alpha(border.a / 2);
      for (name, color) in [
         ("border-subtle", border),
         ("border-normal", border),
         ("border-faint", faint),
         ("border-strong", strong),
         ("app-border-frame", border),
         ("background-modifier-accent", border),
         ("input-border-default", border),
      ] {
         tokens.insert(name.to_owned(), color);
      }
   }
}

fn expand_status(vars: &BTreeMap<String, String>, tokens: &mut BTreeMap<String, Color>) {
   if let Some(positive) = pick(vars, &["--status-positive", "--online", "--online-color", "--green-360"]) {
      for name in ["status-positive", "text-feedback-positive", "icon-feedback-positive"] {
         tokens.insert(name.to_owned(), positive);
      }
   }
   if let Some(warning) = pick(vars, &["--status-warning", "--idle", "--idle-color", "--yellow-300"]) {
      for name in ["status-warning", "text-feedback-warning", "icon-feedback-warning"] {
         tokens.insert(name.to_owned(), warning);
      }
   }
   if let Some(danger) = pick(vars, &["--status-danger", "--dnd", "--dnd-color", "--red-400"]) {
      for name in [
         "status-danger",
         "text-feedback-critical",
         "icon-feedback-critical",
         "button-danger-background",
      ] {
         tokens.insert(name.to_owned(), danger);
      }
   }
   if let Some(offline) = pick(vars, &["--offline", "--offline-color"]) {
      tokens.insert("status-offline".to_owned(), offline);
   }
   if let Some(link) = pick(vars, &["--text-link"]) {
      tokens.insert("text-link".to_owned(), link);
   }
}

fn enforce_text_contrast(tokens: &mut BTreeMap<String, Color>) {
   const GROUPS: &[(&[&str], f32)] = &[
      (
         &[
            "text-default",
            "text-normal",
            "text-strong",
            "header-primary",
            "interactive-text-active",
            "interactive-active",
            "input-text-default",
         ],
         5.5,
      ),
      (
         &[
            "interactive-text-default",
            "interactive-normal",
            "interactive-text-hover",
            "interactive-hover",
            "channels-default",
            "channel-icon",
            "text-subtle",
            "icon-default",
            "icon-strong",
            "interactive-icon-default",
            "interactive-icon-hover",
            "interactive-icon-active",
            "icon-subtle",
            "input-icon-default",
         ],
         4.0,
      ),
      (
         &[
            "text-muted",
            "header-secondary",
            "interactive-muted",
            "interactive-text-muted",
            "input-placeholder-text-default",
            "channel-text-area-placeholder",
            "chat-text-muted",
            "icon-muted",
         ],
         2.8,
      ),
   ];
   let Some(&bg) = tokens
      .get("background-base-low")
      .or_else(|| tokens.get("background-base-lower"))
   else {
      return;
   };
   for &(keys, min_ratio) in GROUPS {
      for &key in keys {
         if let Some(color) = tokens.get_mut(key) {
            *color = color.ensure_contrast_against(bg, min_ratio);
         }
      }
   }
}

/// Expands high-level aliases first, then applies every explicit `--<token>`
/// color override on top so direct Mana tokens always take precedence.
#[must_use]
pub fn build_token_map(
   resolved_vars: &BTreeMap<String, String>,
   mode: ThemeMode,
) -> BTreeMap<String, Color> {
   let mut tokens = BTreeMap::new();
   expand_surfaces(resolved_vars, mode, &mut tokens);
   expand_accent(resolved_vars, &mut tokens);
   expand_text_and_borders(resolved_vars, mode, &mut tokens);
   expand_status(resolved_vars, &mut tokens);

   for (raw_key, raw_val) in resolved_vars {
      if is_control_var(raw_key) || is_alias_only(raw_key) {
         continue;
      }
      let Some(token_name) = raw_key.strip_prefix("--") else {
         continue;
      };
      if let Some(color) = parse_css_color(raw_val) {
         tokens.insert(token_name.to_owned(), color);
      }
   }

   enforce_text_contrast(&mut tokens);
   tokens
}
