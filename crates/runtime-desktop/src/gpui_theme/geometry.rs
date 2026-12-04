//! GPUI splits a rounded quad into an optional square fill and up to four edge
//! strips. Their masks fit the original radius. When the radius grows, drawing
//! one rounded strip across the visible partition keeps both fill and outline
//! on the new curve.

pub(super) const QUAD_SIZE: usize = 160;
const MAX_RADIUS: f32 = 64.0;

#[derive(Clone, Copy)]
struct Rect {
   left:   f32,
   top:    f32,
   right:  f32,
   bottom: f32,
}

impl Rect {
   fn read(bytes: &[u8], at: usize) -> Option<Self> {
      let [x, y, w, h] = read4(bytes, at);
      let rect = Self::corners(x, y, x + w, y + h);
      (rect.xywh().into_iter().all(f32::is_finite) && !rect.is_empty()).then_some(rect)
   }

   const fn corners(left: f32, top: f32, right: f32, bottom: f32) -> Self {
      Self {
         left,
         top,
         right,
         bottom,
      }
   }

   fn xywh(self) -> [f32; 4] {
      [
         self.left,
         self.top,
         self.right - self.left,
         self.bottom - self.top,
      ]
   }

   fn is_empty(self) -> bool {
      self.right <= self.left || self.bottom <= self.top
   }

   const fn intersect(self, other: Self) -> Self {
      Self::corners(
         self.left.max(other.left),
         self.top.max(other.top),
         self.right.min(other.right),
         self.bottom.min(other.bottom),
      )
   }

   const fn join(self, other: Self) -> Self {
      Self::corners(
         self.left.min(other.left),
         self.top.min(other.top),
         self.right.max(other.right),
         self.bottom.max(other.bottom),
      )
   }

   fn matches(self, other: Self) -> bool {
      // Recovering far edges from stored extents can lose float precision.
      [
         self.left - other.left,
         self.top - other.top,
         self.right - other.right,
         self.bottom - other.bottom,
      ]
      .into_iter()
      .all(|distance| distance.abs() <= 0.001)
   }
}

struct Partition {
   count: usize,
   strip: usize,
   clip:  Rect,
}

/// GPUI's `Window::largest_border_interior` includes one pixel for
/// antialiasing.
#[expect(
   clippy::imprecise_flops,
   clippy::suboptimal_flops,
   reason = "match GPUI's split-mask arithmetic"
)]
fn border_interior(bounds: Rect, radii: [f32; 4], widths: [f32; 4]) -> Rect {
   let [_, _, w, h] = bounds.xywh();
   let diagonal = (w * w + h * h).sqrt();
   let cos = h / diagonal;
   let sin = w / diagonal;
   let [top, right, bottom, left] = widths;
   let [tl, tr, br, bl] = radii;
   let inset = |r: f32, x: f32, y: f32| [x.max(r - (r - x) * cos), y.max(r - (r - y) * sin)];
   let tl = inset(tl, left, top);
   let tr = inset(tr, right, top);
   let br = inset(br, right, bottom);
   let bl = inset(bl, left, bottom);
   Rect::corners(
      bounds.left + tl[0].max(bl[0]) + 1.0,
      bounds.top + tl[1].max(tr[1]) + 1.0,
      bounds.right - tr[0].max(br[0]) - 1.0,
      bounds.bottom - bl[1].max(br[1]) - 1.0,
   )
}

fn has_background(quad: &[u8]) -> Option<bool> {
   let alpha = |at| read4(quad, at)[3] != 0.0;
   // A gradient can be visible at either stop. The other paints use one color.
   match u32::from_le_bytes(quad[40..44].try_into().ok()?) {
      0 | 2 | 3 => Some(alpha(48)),
      1 => Some(alpha(68) || alpha(88)),
      _ => None,
   }
}

fn partition(quads: &[u8], scale: f32) -> Option<Partition> {
   let first = quads.get(..QUAD_SIZE)?;
   let center = first[128..160].iter().all(|byte| *byte == 0);
   let shape = quads.get(usize::from(center) * QUAD_SIZE..(usize::from(center) + 1) * QUAD_SIZE)?;
   if first[..24] != shape[..24] || first[40..128] != shape[40..128] {
      return None;
   }
   let bounds = Rect::read(shape, 8)?;
   let radii = read4(shape, 128);
   let widths = read4(shape, 144);
   if !radii
      .into_iter()
      .chain(widths)
      .all(|v| v.is_finite() && v >= 0.0)
      || !scaled_radii(read4(shape, 8), radii, scale)
         .into_iter()
         .zip(radii)
         .any(|(new, old)| new > old)
   {
      return None;
   }
   let inner = border_interior(bounds, radii, widths);
   if inner.is_empty() || !inner.xywh().into_iter().all(f32::is_finite) {
      return None;
   }
   let filled = has_background(shape)?;
   let regions = [
      inner,
      Rect::corners(bounds.left, bounds.top, bounds.right, inner.top),
      Rect::corners(bounds.left, inner.bottom, bounds.right, bounds.bottom),
      Rect::corners(bounds.left, inner.top, inner.left, inner.bottom),
      Rect::corners(inner.right, inner.top, bounds.right, inner.bottom),
   ];
   let mut masks = [bounds; 5];
   let mut count = 0;
   for (i, quad) in quads.as_chunks::<QUAD_SIZE>().0.iter().take(5).enumerate() {
      if quad[..24] != shape[..24]
         || quad[40..128] != shape[40..128]
         || (i > 0 || !center) && quad[128..160] != shape[128..160]
      {
         break;
      }
      let Some(mask) = Rect::read(quad, 24) else {
         break;
      };
      if !mask.intersect(bounds).matches(mask) {
         break;
      }
      masks[i] = mask;
      count += 1;
   }
   // At most five pieces are considered. Never search past another paint or
   // merge same-bounds layers without proving the complete visible partition.
   for count in (2..=count).rev() {
      let clip = masks[1..count]
         .iter()
         .fold(masks[0], |clip, mask| clip.join(*mask));
      // Two outline strips could come from independent clips. Joining them
      // must not expose any of the interior omitted by both masks.
      if !filled && count == 2 && !clip.intersect(inner).is_empty() {
         continue;
      }
      let mut next = 0;
      let mut valid = true;
      for (i, region) in regions.iter().enumerate().skip(usize::from(!filled)) {
         let visible = region.intersect(clip);
         if visible.is_empty() {
            continue;
         }
         if next == count || (i == 0) != (center && next == 0) || !visible.matches(masks[next]) {
            valid = false;
            break;
         }
         next += 1;
      }
      if valid && next == count {
         return Some(Partition {
            count,
            clip,
            strip: usize::from(center),
         });
      }
   }
   None
}

/// Draws each recognized partition once, within the bounds of its visible
/// masks.
pub(super) fn repair_quad_partitions(
   quads: &mut [u8],
   scale: f32,
   mut save: impl FnMut(usize, [f32; 4]),
) {
   let mut offset = 0;
   while offset + QUAD_SIZE <= quads.len() {
      let Some(group) = partition(&quads[offset..], scale) else {
         offset += QUAD_SIZE;
         continue;
      };
      for i in 0..group.count {
         let at = offset + i * QUAD_SIZE + 24;
         save(at, read4(quads, at));
         let mask = if i == group.strip {
            group.clip.xywh()
         } else {
            [0.0; 4]
         };
         write4(quads, at, mask);
      }
      offset += group.count * QUAD_SIZE;
   }
}

pub(super) fn scaled_radii(bounds: [f32; 4], radii: [f32; 4], scale: f32) -> [f32; 4] {
   let [_, _, w, h] = bounds;
   let half_min = if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
      (0.5 * w.min(h)).min(MAX_RADIUS)
   } else {
      MAX_RADIUS
   };
   radii.map(|r| {
      if r > 0.5 && r < 24.0 {
         (r * scale).clamp(0.0, half_min)
      } else {
         r
      }
   })
}

pub(super) fn read4(buf: &[u8], at: usize) -> [f32; 4] {
   std::array::from_fn(|i| {
      f32::from_le_bytes(
         buf[at + 4 * i..at + 4 * i + 4]
            .try_into()
            .unwrap_or_default(),
      )
   })
}

pub(super) fn write4(buf: &mut [u8], at: usize, value: [f32; 4]) {
   for (i, x) in value.iter().enumerate() {
      buf[at + 4 * i..at + 4 * i + 4].copy_from_slice(&x.to_le_bytes());
   }
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct SceneReport {
   pub win_w:           f32,
   pub win_h:           f32,
   pub dpi:             f32,
   pub total_quads:     usize,
   pub backdrops:       usize,
   pub wrappers:        usize,
   pub hidden_dividers: usize,
   pub leaf_panes:      Vec<[f32; 4]>,
}

#[derive(Clone, Copy)]
enum PanelRole {
   Frame,
   Leaf,
}

impl Rect {
   fn area(self) -> f32 {
      if self.is_empty() {
         0.0
      } else {
         (self.right - self.left) * (self.bottom - self.top)
      }
   }

   const fn inset_all(self, amount: f32) -> Self {
      Self::corners(
         self.left + amount,
         self.top + amount,
         self.right - amount,
         self.bottom - amount,
      )
   }

   fn near_matches(self, other: Self, tol: f32) -> bool {
      (self.left - other.left).abs() <= tol
         && (self.top - other.top).abs() <= tol
         && (self.right - other.right).abs() <= tol
         && (self.bottom - other.bottom).abs() <= tol
   }
}

fn is_solid_quad(quad: &[u8]) -> Option<[f32; 4]> {
   let tag = u32::from_le_bytes(quad[40..44].try_into().ok()?);
   if tag != 0 {
      return None;
   }
   let color = read4(quad, 48);
   color[3].is_finite().then_some(color)
}

fn find_window_size(quads: &[u8], dpi: f32) -> (f32, f32) {
   let mut best_area = 0.0_f32;
   let mut win = (0.0_f32, 0.0_f32);
   for quad in quads.as_chunks::<QUAD_SIZE>().0 {
      let Some(rect) = Rect::read(quad, 8) else {
         continue;
      };
      let [_, _, w, h] = rect.xywh();
      if rect.left <= 6.0 * dpi && rect.top <= 6.0 * dpi && w >= 400.0 * dpi && h >= 300.0 * dpi {
         let area = rect.area();
         if area > best_area {
            best_area = area;
            win = (w, h);
         }
      }
   }
   win
}

struct StructuralQuad {
   idx:    usize,
   bounds: Rect,
   bg:     [f32; 4],
   role:   PanelRole,
}

fn collect_rounded_rects(items: &[u8], dpi: f32) -> (Vec<Rect>, Option<Rect>) {
   let mut rounded = Vec::new();
   let mut bottom_card: Option<Rect> = None;
   for quad in items.as_chunks::<QUAD_SIZE>().0 {
      let radii = read4(quad, 128);
      if !radii.iter().any(|&r| r > 1.5 * dpi) {
         continue;
      }
      let Some(bounds) = Rect::read(quad, 8) else {
         continue;
      };
      let [x, y, w, h] = bounds.xywh();
      if w >= 40.0 * dpi && h >= 28.0 * dpi {
         rounded.push(bounds);
         if x <= 32.0 * dpi
            && w >= 200.0 * dpi
            && w <= 450.0 * dpi
            && h >= 40.0 * dpi
            && h <= 88.0 * dpi
            && y > 300.0 * dpi
         {
            bottom_card = Some(bounds);
         }
      }
   }
   (rounded, bottom_card)
}

fn collect_structural_quads(
   items: &[u8],
   rounded: &[Rect],
   dpi: f32,
) -> Vec<(usize, Rect, [f32; 4])> {
   let min_w = 48.0 * dpi;
   let min_h = 36.0 * dpi;
   let mut candidates = Vec::new();
   for (idx, quad) in items.as_chunks::<QUAD_SIZE>().0.iter().enumerate() {
      let Some(bg) = is_solid_quad(quad) else {
         continue;
      };
      if bg[3] < 0.90 {
         continue;
      }
      let Some(bounds) = Rect::read(quad, 8) else {
         continue;
      };
      let [_, _, w, h] = bounds.xywh();
      if w < min_w || h < min_h {
         continue;
      }
      let radii = read4(quad, 128);
      if radii.iter().filter(|&&r| r <= 1.5 * dpi).count() < 2 {
         continue;
      }
      // GPUI splits rounded boxes into an unrounded center fill followed by
      // rounded edge strips with matching bounds; never treat those fills as panels.
      if rounded.iter().any(|other| other.matches(bounds)) {
         continue;
      }
      candidates.push((idx, bounds, bg));
   }
   candidates
}

fn is_header_host(rect: Rect, candidates: &[(usize, Rect, [f32; 4])], dpi: f32) -> Option<Rect> {
   let child = candidates.iter().find(|&&(_, other, _)| {
      other.left >= 2.0f32.mul_add(-dpi, rect.left)
         && other.right <= 2.0f32.mul_add(dpi, rect.right)
         && other.right - other.left >= (rect.right - rect.left) * 0.95
         && other.top > 24.0f32.mul_add(dpi, rect.top)
         && other.top <= 72.0f32.mul_add(dpi, rect.top)
         && (other.bottom - rect.bottom).abs() <= 4.0 * dpi
   })?;
   Some(Rect::corners(rect.left, rect.top, rect.right, child.1.top))
}

fn trim_sibling_splits(out: &mut [StructuralQuad], bottom_card: Option<Rect>, win_h: f32, dpi: f32) {
   let leaf_rects: Vec<Rect> = out
      .iter()
      .filter_map(|e| matches!(e.role, PanelRole::Leaf).then_some(e.bounds))
      .collect();
   for entry in out.iter_mut() {
      if !matches!(entry.role, PanelRole::Leaf) {
         continue;
      }
      let rect = entry.bounds;
      for &other in &leaf_rects {
         if other.left > 150.0f32.mul_add(dpi, rect.left)
            && (other.right - rect.right).abs() <= 8.0 * dpi
            && (other.top - rect.top).abs() <= 8.0 * dpi
            && (other.bottom - rect.bottom).abs() <= 8.0 * dpi
         {
            entry.bounds = Rect::corners(rect.left, rect.top, other.left, rect.bottom);
         }
      }
      if let Some(card) = bottom_card
         && entry.bounds.left <= card.right
         && entry.bounds.right >= card.left
         && (entry.bounds.bottom - win_h).abs() <= 8.0 * dpi
         && card.top > 80.0f32.mul_add(dpi, entry.bounds.top)
      {
         entry.bounds.bottom = 2.0f32.mul_add(-dpi, card.top);
      }
   }
}

fn classify_structural_quads(
   candidates: &[(usize, Rect, [f32; 4])],
   win_w: f32,
   win_h: f32,
   dpi: f32,
) -> (Vec<StructuralQuad>, usize, usize) {
   let mut out = Vec::with_capacity(candidates.len());
   let mut backdrops = 0usize;
   let mut wrappers = 0usize;
   for (i, &(idx, mut rect, bg)) in candidates.iter().enumerate() {
      let [_, top, w, h] = rect.xywh();
      let has_dup_above = candidates[i + 1..]
         .iter()
         .any(|&(_, other, _)| other.near_matches(rect, 2.0 * dpi));
      let role = if w >= 8.0f32.mul_add(-dpi, win_w) && h >= 8.0f32.mul_add(-dpi, win_h) {
         backdrops += 1;
         PanelRole::Frame
      } else if top <= 4.0 * dpi && h <= 48.0 * dpi && w >= win_w * 0.45 {
         PanelRole::Frame
      } else if has_dup_above {
         wrappers += 1;
         PanelRole::Frame
      } else if let Some(header_rect) = is_header_host(rect, &candidates[i + 1..], dpi) {
         rect = header_rect;
         PanelRole::Leaf
      } else if is_wrapper_rect(idx, rect, candidates) {
         wrappers += 1;
         PanelRole::Frame
      } else {
         PanelRole::Leaf
      };
      out.push(StructuralQuad {
         idx,
         bounds: rect,
         bg,
         role,
      });
   }
   (out, backdrops, wrappers)
}

fn is_wrapper_rect(idx: usize, rect: Rect, candidates: &[(usize, Rect, [f32; 4])]) -> bool {
   let parent_area = rect.area();
   let mut child_sum = 0.0_f32;
   let mut child_count = 0usize;
   for &(other_idx, other, _) in candidates {
      if other_idx == idx {
         continue;
      }
      let oa = other.area();
      if oa >= 0.92 * parent_area {
         continue;
      }
      let inter = rect.intersect(other).area();
      if inter >= 0.70 * oa {
         child_sum += inter;
         child_count += 1;
      }
   }
   child_count >= 2 && child_sum >= 0.65 * parent_area
}

#[expect(
   clippy::too_many_arguments,
   reason = "passes precomputed HSLA colors and geometry save callback cleanly"
)]
fn style_leaf_quad(
   quad: &mut [u8],
   base: usize,
   bounds: Rect,
   orig_bg: [f32; 4],
   style: phoenix_themes::PanelStyle,
   panel_hsla: [f32; 4],
   border_hsla: [f32; 4],
   dpi: f32,
   save: &mut impl FnMut(usize, [f32; 4]),
) -> Option<[f32; 4]> {
   let inset = (style.gap * 0.5).clamp(2.5, 5.0) * dpi;
   let [_, _, w, h] = bounds.xywh();
   let eff_inset = inset
      .min(24.0f32.mul_add(-dpi, w).max(0.0) * 0.5)
      .min(24.0f32.mul_add(-dpi, h).max(0.0) * 0.5);
   if eff_inset < 1.0 {
      return None;
   }
   let orig_bounds = read4(quad, 8);
   let new_bounds = bounds.inset_all(eff_inset);
   let [nx, ny, nw, nh] = new_bounds.xywh();
   save(base + 8, orig_bounds);
   write4(quad, 8, [nx, ny, nw, nh]);
   save(base + 48, orig_bg);
   write4(quad, 48, panel_hsla);
   if let Some(orig_mask) = Rect::read(quad, 24) {
      let clipped = orig_mask.intersect(new_bounds);
      save(base + 24, orig_mask.xywh());
      write4(
         quad,
         24,
         if clipped.is_empty() { [0.0; 4] } else { clipped.xywh() },
      );
   }
   let r = (style.radius * dpi).min(0.45 * nw.min(nh));
   save(base + 128, read4(quad, 128));
   write4(quad, 128, [r, r, r, r]);
   if style.border_width > 0.0 {
      let bw = style.border_width * dpi;
      save(base + 112, read4(quad, 112));
      save(base + 144, read4(quad, 144));
      write4(quad, 112, border_hsla);
      write4(quad, 144, [bw, bw, bw, bw]);
   }
   Some([nx, ny, nw, nh])
}

fn hide_seam_dividers(
   items: &mut [u8],
   win_w: f32,
   win_h: f32,
   dpi: f32,
   save: &mut impl FnMut(usize, [f32; 4]),
) -> usize {
   let mut hidden = 0usize;
   for (idx, quad) in items.as_chunks_mut::<QUAD_SIZE>().0.iter_mut().enumerate() {
      let Some(bounds) = Rect::read(quad, 8) else {
         continue;
      };
      let [_, y, w, h] = bounds.xywh();
      let is_vert_seam = w <= 2.5 * dpi && h >= 0.30 * win_h;
      let is_horiz_seam = h <= 2.5 * dpi && w >= 0.25 * win_w && y > 36.0 * dpi;
      if is_vert_seam || is_horiz_seam {
         let orig_mask = read4(quad, 24);
         if orig_mask[2] > 0.0 && orig_mask[3] > 0.0 {
            save(idx * QUAD_SIZE + 24, orig_mask);
            write4(quad, 24, [0.0; 4]);
            hidden += 1;
         }
      }
   }
   hidden
}

pub(super) fn style_panel_quads(
   items: &mut [u8],
   style: phoenix_themes::PanelStyle,
   dpi: f32,
   mut save: impl FnMut(usize, [f32; 4]),
) -> Option<SceneReport> {
   let total_quads = items.len() / QUAD_SIZE;
   let (win_w, win_h) = find_window_size(items, dpi);
   if win_w <= 0.0 || win_h <= 0.0 {
      return None;
   }
   let (rounded, bottom_card) = collect_rounded_rects(items, dpi);
   let candidates = collect_structural_quads(items, &rounded, dpi);
   let (mut classified, backdrops, wrappers) =
      classify_structural_quads(&candidates, win_w, win_h, dpi);
   trim_sibling_splits(&mut classified, bottom_card, win_h, dpi);
   let frame_hsla = crate::mana_theme::color_to_hsla(style.frame_color, None);
   let panel_hsla = crate::mana_theme::color_to_hsla(style.panel_color, None);
   let border_hsla = crate::mana_theme::color_to_hsla(style.border_color, None);
   let mut leaf_panes = Vec::new();
   for entry in classified {
      let base = entry.idx * QUAD_SIZE;
      let quad = &mut items[base..base + QUAD_SIZE];
      match entry.role {
         PanelRole::Frame => {
            save(base + 48, entry.bg);
            write4(quad, 48, frame_hsla);
         },
         PanelRole::Leaf => {
            if let Some(rect) = style_leaf_quad(
               quad,
               base,
               entry.bounds,
               entry.bg,
               style,
               panel_hsla,
               border_hsla,
               dpi,
               &mut save,
            ) {
               leaf_panes.push(rect);
            }
         },
      }
   }
   let hidden_dividers = hide_seam_dividers(items, win_w, win_h, dpi, &mut save);
   Some(SceneReport {
      win_w,
      win_h,
      dpi,
      total_quads,
      backdrops,
      wrappers,
      hidden_dividers,
      leaf_panes,
   })
}
