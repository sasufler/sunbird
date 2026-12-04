//! Canonical sRGB/HSLA color types, CSS color parsing, and WCAG contrast helpers.

/// 8-bit sRGB color with alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color {
   pub r: u8,
   pub g: u8,
   pub b: u8,
   pub a: u8,
}

/// Hue, saturation, lightness, alpha, each normalized to `0.0..=1.0`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hsla {
   pub h: f32,
   pub s: f32,
   pub l: f32,
   pub a: f32,
}

/// Clamps to `0.0..=1.0`, treating `NaN` as `0.0`.
#[must_use]
pub const fn clamp01(v: f32) -> f32 {
   if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) }
}

fn channel_to_u8(v: f32) -> u8 {
   let scaled = (clamp01(v) * 255.0).round();
   // `scaled` is guaranteed finite in `0.0..=255.0`.
   #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
   {
      scaled as u8
   }
}

impl Color {
   pub const WHITE: Self = Self::rgb(255, 255, 255);
   pub const DARK_INK: Self = Self::rgb(17, 18, 20);
   pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);

   #[must_use]
   pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
      Self { r, g, b, a: 255 }
   }

   #[must_use]
   pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
      Self { r, g, b, a }
   }

   /// Packs channels as `0xRRGGBBAA`.
   #[must_use]
   pub const fn to_rgba_u32(self) -> u32 {
      u32::from_be_bytes([self.r, self.g, self.b, self.a])
   }

   /// Unpacks `0xRRGGBBAA`.
   #[must_use]
   pub const fn from_rgba_u32(packed: u32) -> Self {
      let [r, g, b, a] = packed.to_be_bytes();
      Self { r, g, b, a }
   }

   /// Packs channels as `0xAARRGGBB`.
   #[must_use]
   pub const fn to_argb_u32(self) -> u32 {
      u32::from_be_bytes([self.a, self.r, self.g, self.b])
   }

   /// Unpacks `0xAARRGGBB`.
   #[must_use]
   pub const fn from_argb_u32(packed: u32) -> Self {
      let [a, r, g, b] = packed.to_be_bytes();
      Self { r, g, b, a }
   }

   #[must_use]
   pub const fn with_alpha(self, a: u8) -> Self {
      Self { a, ..self }
   }

   #[must_use]
   pub fn with_alpha_f32(self, a: f32) -> Self {
      self.with_alpha(channel_to_u8(a))
   }

   #[must_use]
   pub fn to_hex(self) -> String {
      if self.a == 255 {
         format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
      } else {
         format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
      }
   }

   #[must_use]
   pub fn to_hsla(self) -> Hsla {
      rgb_to_hsla(
         f32::from(self.r) / 255.0,
         f32::from(self.g) / 255.0,
         f32::from(self.b) / 255.0,
         f32::from(self.a) / 255.0,
      )
   }

   #[must_use]
   pub fn from_hsla(hsla: Hsla) -> Self {
      let hue = if hsla.h.is_finite() {
         hsla.h.rem_euclid(1.0)
      } else {
         0.0
      };
      let sat = clamp01(hsla.s);
      let light = clamp01(hsla.l);
      let alpha = clamp01(hsla.a);
      if sat <= 1.0e-6 {
         let gray = channel_to_u8(light);
         return Self::rgba(gray, gray, gray, channel_to_u8(alpha));
      }
      let hi = if light < 0.5 {
         light * (1.0 + sat)
      } else {
         light.mul_add(-sat, light + sat)
      };
      let lo = 2.0f32.mul_add(light, -hi);
      let hue_to_rgb = |mut t: f32| -> f32 {
         if t < 0.0 {
            t += 1.0;
         }
         if t > 1.0 {
            t -= 1.0;
         }
         if t < 1.0 / 6.0 {
            return (hi - lo).mul_add(6.0 * t, lo);
         }
         if t < 0.5 {
            return hi;
         }
         if t < 2.0 / 3.0 {
            return (hi - lo).mul_add((2.0 / 3.0 - t) * 6.0, lo);
         }
         lo
      };
      Self::rgba(
         channel_to_u8(hue_to_rgb(hue + 1.0 / 3.0)),
         channel_to_u8(hue_to_rgb(hue)),
         channel_to_u8(hue_to_rgb(hue - 1.0 / 3.0)),
         channel_to_u8(alpha),
      )
   }

   /// Shifts HSL lightness by `delta` (positive brightens, negative darkens).
   #[must_use]
   pub fn shift_lightness(self, delta: f32) -> Self {
      let mut hsla = self.to_hsla();
      hsla.l = clamp01(hsla.l + delta);
      Self::from_hsla(hsla)
   }

   /// Linear sRGB blend from `self` toward `other` by `t` in `0.0..=1.0`.
   #[must_use]
   pub fn mix(self, other: Self, t: f32) -> Self {
      let t = clamp01(t);
      let blend = |a: u8, b: u8| -> u8 {
         let af = f32::from(a);
         let bf = f32::from(b);
         channel_to_u8((bf - af).mul_add(t, af) / 255.0)
      };
      Self::rgba(
         blend(self.r, other.r),
         blend(self.g, other.g),
         blend(self.b, other.b),
         blend(self.a, other.a),
      )
   }

   /// WCAG 2.1 relative luminance in `0.0..=1.0`.
   #[must_use]
   pub fn relative_luminance(self) -> f32 {
      let linear = |channel: u8| -> f32 {
         let s = f32::from(channel) / 255.0;
         if s <= 0.03928 {
            s / 12.92
         } else {
            ((s + 0.055) / 1.055).powf(2.4)
         }
      };
      0.2126f32.mul_add(
         linear(self.r),
         0.7152f32.mul_add(linear(self.g), 0.0722 * linear(self.b)),
      )
   }

   /// WCAG 2.1 contrast ratio in `1.0..=21.0`.
   #[must_use]
   pub fn contrast_ratio(self, other: Self) -> f32 {
      let l1 = self.relative_luminance();
      let l2 = other.relative_luminance();
      let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
      (hi + 0.05) / (lo + 0.05)
   }

   /// Picks white or dark ink, whichever gives higher WCAG contrast on `self`.
   #[must_use]
   pub fn readable_foreground(self) -> Self {
      if self.contrast_ratio(Self::WHITE) >= self.contrast_ratio(Self::DARK_INK) {
         Self::WHITE
      } else {
         Self::DARK_INK
      }
   }

   /// Preserves hue, saturation, and alpha while adjusting lightness toward
   /// `min_ratio` WCAG contrast against `bg`.
   #[must_use]
   pub fn ensure_contrast_against(self, bg: Self, min_ratio: f32) -> Self {
      if self.a == 0 || !min_ratio.is_finite() || self.contrast_ratio(bg) >= min_ratio {
         return self;
      }
      let orig = self.to_hsla();
      let brighten = bg.relative_luminance() < 0.5;
      let mut lo = orig.l;
      let mut hi = if brighten { 1.0_f32 } else { 0.0_f32 };
      let extreme = Self::from_hsla(Hsla { l: hi, ..orig });
      if extreme.contrast_ratio(bg) < min_ratio {
         return extreme;
      }
      for _ in 0..12 {
         let mid = f32::midpoint(lo, hi);
         let cand = Self::from_hsla(Hsla { l: mid, ..orig });
         if cand.contrast_ratio(bg) >= min_ratio {
            hi = mid;
         } else {
            lo = mid;
         }
      }
      Self::from_hsla(Hsla { l: hi, ..orig })
   }
}

#[must_use]
#[expect(clippy::many_single_char_names, reason = "standard color channels")]
pub fn rgb_to_hsla(r: f32, g: f32, b: f32, a: f32) -> Hsla {
   let (r, g, b, a) = (clamp01(r), clamp01(g), clamp01(b), clamp01(a));
   let (max, min) = (r.max(g).max(b), r.min(g).min(b));
   let delta = max - min;
   let l = f32::midpoint(max, min);
   if delta <= 1.0e-6 {
      return Hsla {
         h: 0.0,
         s: 0.0,
         l,
         a,
      };
   }
   let s = if l > 0.5 {
      delta / (2.0 - max - min)
   } else {
      delta / (max + min)
   };
   let h = if (max - r).abs() <= f32::EPSILON {
      (g - b) / delta + if g < b { 6.0 } else { 0.0 }
   } else if (max - g).abs() <= f32::EPSILON {
      (b - r) / delta + 2.0
   } else {
      (r - g) / delta + 4.0
   };
   Hsla {
      h: (h / 6.0).rem_euclid(1.0),
      s,
      l,
      a,
   }
}

/// Parses a leading finite number and its trailing unit slice.
pub(crate) fn parse_number(s: &str) -> Option<(f32, &str)> {
   let end = s
      .char_indices()
      .find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || (i == 0 && matches!(c, '+' | '-'))))
      .map_or(s.len(), |(i, _)| i);
   let v: f32 = s[..end].parse().ok()?;
   v.is_finite().then_some((v, &s[end..]))
}

fn split_top_level_args(inner: &str) -> Vec<&str> {
   let mut out = Vec::new();
   let bytes = inner.as_bytes();
   let mut depth = 0usize;
   let mut start: Option<usize> = None;
   for (i, &b) in bytes.iter().enumerate() {
      match b {
         b'(' => {
            if start.is_none() {
               start = Some(i);
            }
            depth += 1;
         },
         b')' => depth = depth.saturating_sub(1),
         b' ' | b',' | b'/' | b'\t' if depth == 0 => {
            if let Some(s) = start.take() {
               out.push(&inner[s..i]);
            }
         },
         _ => {
            if start.is_none() {
               start = Some(i);
            }
         },
      }
   }
   if let Some(s) = start {
      out.push(&inner[s..]);
   }
   out
}

#[derive(Clone, Copy)]
struct CalcVal {
   val:  f32,
   unit: &'static str,
}

fn static_unit(unit: &str) -> Option<&'static str> {
   match unit {
      "" => Some(""),
      "%" => Some("%"),
      "deg" => Some("deg"),
      "rad" => Some("rad"),
      "grad" => Some("grad"),
      "turn" => Some("turn"),
      _ => None,
   }
}

struct CalcParser<'a> {
   src:   &'a [u8],
   pos:   usize,
   depth: usize,
}

impl CalcParser<'_> {
   const fn skip_ws(&mut self) {
      while self.pos < self.src.len() && self.src[self.pos].is_ascii_whitespace() {
         self.pos += 1;
      }
   }

   fn parse_expr(&mut self) -> Option<CalcVal> {
      let mut left = self.parse_term()?;
      loop {
         self.skip_ws();
         let Some(&op) = self.src.get(self.pos) else {
            break;
         };
         if op != b'+' && op != b'-' {
            break;
         }
         self.pos += 1;
         let right = self.parse_term()?;
         let unit = if left.unit.is_empty() {
            right.unit
         } else {
            left.unit
         };
         let val = if op == b'+' {
            left.val + right.val
         } else {
            left.val - right.val
         };
         if !val.is_finite() {
            return None;
         }
         left = CalcVal { val, unit };
      }
      Some(left)
   }

   fn parse_term(&mut self) -> Option<CalcVal> {
      let mut left = self.parse_factor()?;
      loop {
         self.skip_ws();
         let Some(&op) = self.src.get(self.pos) else {
            break;
         };
         if op != b'*' && op != b'/' {
            break;
         }
         self.pos += 1;
         let right = self.parse_factor()?;
         let unit = if left.unit.is_empty() {
            right.unit
         } else {
            left.unit
         };
         let val = if op == b'*' {
            left.val * right.val
         } else {
            if right.val == 0.0 {
               return None;
            }
            left.val / right.val
         };
         if !val.is_finite() {
            return None;
         }
         left = CalcVal { val, unit };
      }
      Some(left)
   }

   fn parse_factor(&mut self) -> Option<CalcVal> {
      self.skip_ws();
      if self.pos >= self.src.len() {
         return None;
      }
      if self.src[self.pos] == b'(' {
         if self.depth >= 8 {
            return None;
         }
         self.pos += 1;
         self.depth += 1;
         let inner = self.parse_expr();
         self.depth -= 1;
         let val = inner?;
         self.skip_ws();
         if self.src.get(self.pos) != Some(&b')') {
            return None;
         }
         self.pos += 1;
         return Some(val);
      }
      let slice = std::str::from_utf8(&self.src[self.pos..]).ok()?;
      let (val, rest) = parse_number(slice)?;
      let unit_len = rest
         .find(|c: char| !(c.is_ascii_alphabetic() || c == '%'))
         .unwrap_or(rest.len());
      let unit = static_unit(&rest[..unit_len])?;
      self.pos = self.src.len() - rest.len() + unit_len;
      Some(CalcVal { val, unit })
   }
}

fn eval_calc(tok: &str) -> Option<(f32, &'static str)> {
   let trimmed = tok.trim();
   let inner = trimmed.strip_prefix("calc(")?.strip_suffix(')')?;
   let mut parser = CalcParser {
      src:   inner.as_bytes(),
      pos:   0,
      depth: 0,
   };
   let res = parser.parse_expr()?;
   parser.skip_ws();
   if parser.pos != parser.src.len() {
      return None;
   }
   Some((res.val, res.unit))
}

fn parse_arg_value(tok: &str) -> Option<(f32, &str)> {
   let trimmed = tok.trim();
   if trimmed.starts_with("calc(") {
      eval_calc(trimmed)
   } else {
      parse_number(trimmed)
   }
}

fn color_args(text: &str) -> Option<Vec<(f32, &str)>> {
   let open = text.find('(')?;
   let close = text.rfind(')')?;
   if close <= open {
      return None;
   }
   let inner = &text[open + 1..close];
   let args = split_top_level_args(inner)
      .into_iter()
      .map(parse_arg_value)
      .collect::<Option<Vec<_>>>()?;
   (3..=4).contains(&args.len()).then_some(args)
}

fn alpha_arg(args: &[(f32, &str)]) -> f32 {
   args
      .get(3)
      .map_or(1.0, |&(v, unit)| if unit == "%" { v / 100.0 } else { v })
}

fn named_css_color(name: &str) -> Option<Color> {
   let rgb = match name {
      "black" => (0x00, 0x00, 0x00),
      "silver" => (0xc0, 0xc0, 0xc0),
      "gray" | "grey" => (0x80, 0x80, 0x80),
      "white" => (0xff, 0xff, 0xff),
      "maroon" => (0x80, 0x00, 0x00),
      "red" => (0xff, 0x00, 0x00),
      "purple" => (0x80, 0x00, 0x80),
      "fuchsia" | "magenta" => (0xff, 0x00, 0xff),
      "green" => (0x00, 0x80, 0x00),
      "lime" => (0x00, 0xff, 0x00),
      "olive" => (0x80, 0x80, 0x00),
      "yellow" => (0xff, 0xff, 0x00),
      "navy" => (0x00, 0x00, 0x80),
      "blue" => (0x00, 0x00, 0xff),
      "teal" => (0x00, 0x80, 0x80),
      "aqua" | "cyan" => (0x00, 0xff, 0xff),
      "orange" => (0xff, 0xa5, 0x00),
      "rebeccapurple" => (0x66, 0x33, 0x99),
      "pink" => (0xff, 0xc0, 0xcb),
      "gold" => (0xff, 0xd7, 0x00),
      "coral" => (0xff, 0x7f, 0x50),
      "crimson" => (0xdc, 0x14, 0x3c),
      "indigo" => (0x4b, 0x00, 0x82),
      "violet" => (0xee, 0x82, 0xee),
      "brown" => (0xa5, 0x2a, 0x2a),
      "darkgray" | "darkgrey" => (0xa9, 0xa9, 0xa9),
      "lightgray" | "lightgrey" => (0xd3, 0xd3, 0xd3),
      "dimgray" | "dimgrey" => (0x69, 0x69, 0x69),
      "slategray" | "slategrey" => (0x70, 0x80, 0x90),
      "cornflowerblue" => (0x64, 0x95, 0xed),
      "dodgerblue" => (0x1e, 0x90, 0xff),
      "deepskyblue" => (0x00, 0xbf, 0xff),
      "royalblue" => (0x41, 0x69, 0xe1),
      "tomato" => (0xff, 0x63, 0x47),
      "orchid" => (0xda, 0x70, 0xd6),
      "plum" => (0xdd, 0xa0, 0xdd),
      "salmon" => (0xfa, 0x80, 0x72),
      "turquoise" => (0x40, 0xe0, 0xd0),
      "lavender" => (0xe6, 0xe6, 0xfa),
      "ivory" => (0xff, 0xff, 0xf0),
      "beige" => (0xf5, 0xf5, 0xdc),
      "khaki" => (0xf0, 0xe6, 0x8c),
      "tan" => (0xd2, 0xb4, 0x8c),
      "wheat" => (0xf5, 0xde, 0xb3),
      _ => return None,
   };
   Some(Color::rgb(rgb.0, rgb.1, rgb.2))
}

fn angle_turns(hue: f32, unit: &str) -> Option<f32> {
   match unit {
      "turn" => Some(hue),
      "grad" => Some(hue / 400.0),
      "rad" => Some(hue / std::f32::consts::TAU),
      "" | "deg" => Some(hue / 360.0),
      _ => None,
   }
}

#[expect(
   clippy::suboptimal_flops,
   reason = "standard OKLab to linear sRGB matrix"
)]
fn oklab_to_color(l: f32, a: f32, b: f32, alpha: f32) -> Color {
   let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
   let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
   let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;

   let lc = l_ * l_ * l_;
   let mc = m_ * m_ * m_;
   let sc = s_ * s_ * s_;

   let lin_r = 4.076_741_7 * lc - 3.307_711_6 * mc + 0.230_969_94 * sc;
   let lin_g = -1.268_438 * lc + 2.609_757_4 * mc - 0.341_319_38 * sc;
   let lin_b = -0.004_196_086_3 * lc - 0.703_418_6 * mc + 1.707_614_7 * sc;

   let encode = |c: f32| -> u8 {
      let c = clamp01(c);
      let srgb = if c <= 0.003_130_8 {
         12.92 * c
      } else {
         1.055 * c.powf(1.0 / 2.4) - 0.055
      };
      channel_to_u8(srgb)
   };

   Color::rgba(
      encode(lin_r),
      encode(lin_g),
      encode(lin_b),
      channel_to_u8(alpha),
   )
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
   let mut parts = Vec::new();
   let mut depth = 0usize;
   let mut start = 0usize;
   for (i, b) in s.bytes().enumerate() {
      match b {
         b'(' => depth += 1,
         b')' => depth = depth.saturating_sub(1),
         b',' if depth == 0 => {
            parts.push(s[start..i].trim());
            start = i + 1;
         },
         _ => {},
      }
   }
   parts.push(s[start..].trim());
   parts
}

fn parse_mix_component(part: &str) -> Option<(Color, Option<f32>)> {
   let tokens = split_top_level_args(part);
   match tokens.as_slice() {
      [c] => Some((parse_css_color(c)?, None)),
      [first, second] => {
         if let Some((pct, "%")) = parse_arg_value(second) {
            Some((parse_css_color(first)?, Some(pct)))
         } else if let Some((pct, "%")) = parse_arg_value(first) {
            Some((parse_css_color(second)?, Some(pct)))
         } else {
            None
         }
      },
      _ => None,
   }
}

fn parse_color_mix(lower: &str) -> Option<Color> {
   let inner = lower.strip_prefix("color-mix(")?.strip_suffix(')')?;
   let parts = split_top_level_commas(inner);
   if parts.len() != 3 || !parts[0].starts_with("in ") {
      return None;
   }
   let (c1, p1) = parse_mix_component(parts[1])?;
   let (c2, p2) = parse_mix_component(parts[2])?;
   let (p1, p2) = match (p1, p2) {
      (None, None) => (50.0, 50.0),
      (Some(a), None) => (a.clamp(0.0, 100.0), (100.0 - a).clamp(0.0, 100.0)),
      (None, Some(b)) => ((100.0 - b).clamp(0.0, 100.0), b.clamp(0.0, 100.0)),
      (Some(a), Some(b)) => (a.max(0.0), b.max(0.0)),
   };
   let sum = p1 + p2;
   if sum <= 0.0 || !sum.is_finite() {
      return None;
   }
   let w1 = p1 / sum;
   let w2 = p2 / sum;
   let a1 = f32::from(c1.a) / 255.0;
   let a2 = f32::from(c2.a) / 255.0;
   let out_a = a1.mul_add(w1, a2 * w2);
   let alpha_mult = clamp01(sum / 100.0);
   if out_a <= 1.0e-6 {
      return Some(Color::TRANSPARENT);
   }
   let premul = |ch1: u8, ch2: u8| -> u8 {
      let pm = (f32::from(ch1) / 255.0 * a1).mul_add(w1, f32::from(ch2) / 255.0 * a2 * w2);
      channel_to_u8(pm / out_a)
   };
   Some(Color::rgba(
      premul(c1.r, c2.r),
      premul(c1.g, c2.g),
      premul(c1.b, c2.b),
      channel_to_u8(out_a * alpha_mult),
   ))
}

fn parse_gradient_stop(part: &str) -> Option<Color> {
   let tokens = split_top_level_args(part);
   let first = *tokens.first()?;
   if matches!(
      first,
      "to"
         | "circle"
         | "ellipse"
         | "at"
         | "closest-side"
         | "closest-corner"
         | "farthest-side"
         | "farthest-corner"
   ) || first.starts_with("in ")
   {
      return None;
   }
   parse_css_color(first)
}

fn parse_gradient_color(lower: &str) -> Option<Color> {
   let inner = lower
      .strip_prefix("linear-gradient(")
      .or_else(|| lower.strip_prefix("radial-gradient("))?
      .strip_suffix(')')?;
   let mut fallback = None;
   for part in split_top_level_commas(inner) {
      let trimmed = part.trim();
      if trimmed.starts_with("to ") {
         continue;
      }
      if let Some(color) = parse_gradient_stop(trimmed) {
         if color.a > 0 {
            return Some(color);
         }
         fallback.get_or_insert(color);
      }
   }
   fallback
}

/// Parses `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb[a]()`, `hsl[a]()`,
/// `oklab()`, `oklch()`, `color-mix()`, `linear-gradient()`,
/// `radial-gradient()`, `transparent`, and common CSS named colors.
#[must_use]
pub fn parse_css_color(raw: &str) -> Option<Color> {
   let lower = raw.trim().to_ascii_lowercase();
   if lower == "transparent" {
      return Some(Color::TRANSPARENT);
   }
   if let Some(named) = named_css_color(&lower) {
      return Some(named);
   }
   if let Some(hex) = lower.strip_prefix('#') {
      let expanded: String = match hex.len() {
         3 => {
            hex.chars()
               .flat_map(|c| [c, c])
               .chain("ff".chars())
               .collect()
         },
         4 => hex.chars().flat_map(|c| [c, c]).collect(),
         6 => format!("{hex}ff"),
         8 => hex.to_owned(),
         _ => return None,
      };
      let [r, g, b, a] = u32::from_str_radix(&expanded, 16).ok()?.to_be_bytes();
      return Some(Color::rgba(r, g, b, a));
   }
   if lower.starts_with("rgb(") || lower.starts_with("rgba(") {
      let args = color_args(&lower)?;
      let ch = |i: usize| -> u8 {
         let (v, unit) = args[i];
         if unit == "%" {
            channel_to_u8(v / 100.0)
         } else {
            channel_to_u8(v / 255.0)
         }
      };
      return Some(Color::rgba(
         ch(0),
         ch(1),
         ch(2),
         channel_to_u8(alpha_arg(&args)),
      ));
   }
   if lower.starts_with("hsl(") || lower.starts_with("hsla(") {
      let args = color_args(&lower)?;
      let (hue, unit) = args[0];
      let turns = angle_turns(hue, unit)?;
      let hsla = Hsla {
         h: turns.rem_euclid(1.0),
         s: clamp01(args[1].0 / 100.0),
         l: clamp01(args[2].0 / 100.0),
         a: clamp01(alpha_arg(&args)),
      };
      return Some(Color::from_hsla(hsla));
   }
   if lower.starts_with("oklab(") {
      let args = color_args(&lower)?;
      let l = if args[0].1 == "%" {
         args[0].0 / 100.0
      } else {
         args[0].0
      };
      let ab = |(v, unit): (f32, &str)| if unit == "%" { v * 0.004 } else { v };
      return Some(oklab_to_color(
         clamp01(l),
         ab(args[1]),
         ab(args[2]),
         alpha_arg(&args),
      ));
   }
   if lower.starts_with("oklch(") {
      let args = color_args(&lower)?;
      let l = if args[0].1 == "%" {
         args[0].0 / 100.0
      } else {
         args[0].0
      };
      let c = if args[1].1 == "%" {
         args[1].0 * 0.004
      } else {
         args[1].0
      }
      .max(0.0);
      let turns = angle_turns(args[2].0, args[2].1)?;
      let rad = turns * std::f32::consts::TAU;
      return Some(oklab_to_color(
         clamp01(l),
         c * rad.cos(),
         c * rad.sin(),
         alpha_arg(&args),
      ));
   }
   if lower.starts_with("color-mix(") {
      return parse_color_mix(&lower);
   }
   if lower.starts_with("linear-gradient(") || lower.starts_with("radial-gradient(") {
      return parse_gradient_color(&lower);
   }
   None
}
