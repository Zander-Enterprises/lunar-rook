//! Per-workspace window icon generation.
//!
//! Each `moon-ide` process owns one workspace and one OS window
//! (Phase 7). To let the user pick the right window out of an
//! alt-tab stack of multiple `moon-ide`s, we paint the window's
//! `_NET_WM_ICON` with a deterministically-coloured badge derived
//! from the workspace id. Same id → same colour across launches.
//!
//! Platform note: on X11 this sets a per-window pixmap that the
//! window manager honours in alt-tab and the taskbar. On Wayland,
//! most compositors look icons up by `app_id` (against the
//! system icon theme / `.desktop` file) and ignore per-window
//! pixmaps, so this is a best-effort affordance there — the
//! function still runs and Tauri still records the icon, the
//! compositor just may not surface it. macOS and Windows pick
//! the per-window icon up.
//!
//! The rendering is hand-rolled RGBA so we don't take a `image`
//! / glyph-rasterizer dependency for what amounts to a few
//! hundred lines of pixel math.

const SIZE: u32 = 128;
const MARGIN: f32 = 6.0;
const CORNER_RADIUS: f32 = 22.0;

/// Agent-activity overlay drawn in the icon's bottom-right corner.
/// `Plain` is the base badge (no dot); `Running` / `Done` add an
/// amber / green dot with a light ring so the state reads at
/// taskbar and tray sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconStatus {
	Plain,
	Running,
	Done,
}

/// Dot geometry: centre + radii picked so the full ring stays
/// inside the rounded square (corner circle centre is at
/// `(100, 100)` with radius 22 for the current MARGIN/RADIUS).
const DOT_CX: f32 = 94.0;
const DOT_CY: f32 = 94.0;
const DOT_R: f32 = 20.0;
const DOT_RING: f32 = 6.0;

/// Near the moon's light tone, so the ring reads as "cut out" of the
/// badge rather than as a third colour.
const RING_RGB: (u8, u8, u8) = (240, 245, 252);
const RUNNING_RGB: (u8, u8, u8) = (255, 159, 10);
const DONE_RGB: (u8, u8, u8) = (48, 209, 88);

/// Build a 128×128 RGBA icon for `workspace_id`. The badge is a
/// rounded square in a workspace-specific colour with the
/// lunar-rook mark on top; the hue does the differentiation.
///
/// `override_color` is an optional user-chosen `#rrggbb` (case-
/// insensitive, 3-char shorthand allowed) that wins over the
/// hash-derived hue. Pass `None` (default for fresh workspaces)
/// or an unparseable string and we silently fall back to the
/// FNV-1a hue, so a corrupted catalog entry never produces an
/// invisible icon.
///
/// Returns row-major RGBA bytes ready to hand to `tauri::image::
/// Image::new(&bytes, SIZE, SIZE)`.
pub fn generate_workspace_icon(workspace_id: &str, override_color: Option<&str>, status: IconStatus) -> Vec<u8> {
	let (r, g, b) = override_color
		.and_then(parse_hex_colour)
		.unwrap_or_else(|| workspace_colour(workspace_id));
	let mut buf = vec![0u8; (SIZE * SIZE * 4) as usize];

	let size = SIZE as f32;
	let rect_x0 = MARGIN;
	let rect_y0 = MARGIN;
	let rect_x1 = size - MARGIN;
	let rect_y1 = size - MARGIN;

	for y in 0..SIZE {
		for x in 0..SIZE {
			let fx = x as f32 + 0.5;
			let fy = y as f32 + 0.5;
			let coverage = rounded_rect_coverage(fx, fy, rect_x0, rect_y0, rect_x1, rect_y1, CORNER_RADIUS);
			if coverage <= 0.0 {
				continue;
			}
			let (pr, pg, pb) = badge_pixel(fx, fy, (r, g, b));
			let idx = ((y * SIZE + x) * 4) as usize;
			buf[idx] = pr;
			buf[idx + 1] = pg;
			buf[idx + 2] = pb;
			// `coverage` is 0..1 from a 3×3 supersample; scaling by
			// 255 gives a soft edge on the rounded corners.
			buf[idx + 3] = (coverage * 255.0).round().clamp(0.0, 255.0) as u8;
		}
	}
	draw_status_dot(&mut buf, status);
	buf
}

// The mark below is a hand-made copy of `companion/artwork/icon.svg`,
// in that file's 512-unit space, with the workspace colour behind it.
const MOON_R: f32 = 216.0;
/// The circle that cuts the crescent out of the moon.
const BITE_CX: f32 = 375.3;
const BITE_R: f32 = 208.0;
/// Rook's outline in its own 33-unit space, curves flattened.
const ROOK: [(f32, f32); 21] = [
	(2.0, 30.0),
	(8.0, 13.0),
	(5.0, 16.0),
	(10.0, 6.0),
	(6.0, 3.0),
	(20.0, 3.0),
	(22.3, 3.3),
	(24.25, 4.25),
	(25.8, 5.8),
	(27.0, 8.0),
	(29.1, 9.25),
	(30.5, 11.0),
	(31.1, 13.25),
	(31.0, 16.0),
	(28.9, 14.8),
	(26.75, 14.25),
	(24.4, 14.3),
	(22.0, 15.0),
	(20.0, 19.0),
	(24.0, 30.0),
	// Closes back to the start.
	(2.0, 30.0),
];
/// The castle cut out of the bottom of the outline.
const CASTLE: [(f32, f32); 18] = [
	(17.0, 30.0),
	(16.0, 25.0),
	(18.0, 23.0),
	(18.0, 19.0),
	(15.0, 19.0),
	(15.0, 21.0),
	(13.0, 21.0),
	(13.0, 19.0),
	(10.0, 19.0),
	(10.0, 21.0),
	(8.0, 21.0),
	(8.0, 19.0),
	(6.0, 19.0),
	(6.0, 23.0),
	(8.0, 25.0),
	(7.0, 30.0),
	// Past the bottom edge, so the cut reaches it.
	(12.0, 30.5),
	(17.0, 30.0),
];
const EYE: [(f32, f32); 4] = [(18.0, 7.0), (23.0, 8.0), (20.0, 10.0), (18.0, 7.0)];

const MOON_RGB: (u8, u8, u8) = (232, 232, 230);
const ROOK_RGB: (u8, u8, u8) = (250, 250, 250);
const ROOK_EDGE_RGB: (u8, u8, u8) = (16, 17, 20);

/// Colour of one opaque badge pixel: the average of a 3×3 supersample
/// of the mark, so its edges stay smooth at tray size.
fn badge_pixel(fx: f32, fy: f32, badge: (u8, u8, u8)) -> (u8, u8, u8) {
	let scale = 512.0 / (SIZE as f32 - 2.0 * MARGIN);
	let mut sum = (0u32, 0u32, 0u32);
	for dy in 0..3 {
		for dx in 0..3 {
			let sx = (fx + (dx as f32 - 1.0) / 3.0 - MARGIN) * scale;
			let sy = (fy + (dy as f32 - 1.0) / 3.0 - MARGIN) * scale;
			let (r, g, b) = mark_colour(sx, sy, badge);
			sum = (sum.0 + u32::from(r), sum.1 + u32::from(g), sum.2 + u32::from(b));
		}
	}
	((sum.0 / 9) as u8, (sum.1 / 9) as u8, (sum.2 / 9) as u8)
}

fn mark_colour(x: f32, y: f32, badge: (u8, u8, u8)) -> (u8, u8, u8) {
	let u = (x - 300.0) / 10.4 + 16.5;
	let v = (y - 262.0) / 10.4 + 16.5;
	let body = in_polygon(u, v, &ROOK) && !in_polygon(u, v, &CASTLE);
	if body && !in_polygon(u, v, &EYE) {
		return ROOK_RGB;
	}
	if body || near_outline(u, v, &ROOK, 1.1) {
		return ROOK_EDGE_RGB;
	}
	let in_moon = (x - 256.0).hypot(y - 256.0) <= MOON_R;
	if in_moon && (x - BITE_CX).hypot(y - 256.0) > BITE_R {
		return MOON_RGB;
	}
	badge
}

/// Even-odd rule: count the edges a ray to the right crosses.
fn in_polygon(x: f32, y: f32, points: &[(f32, f32)]) -> bool {
	let crossings = points
		.windows(2)
		.filter(|edge| {
			let ((x0, y0), (x1, y1)) = (edge[0], edge[1]);
			(y0 > y) != (y1 > y) && x < x0 + (y - y0) / (y1 - y0) * (x1 - x0)
		})
		.count();
	crossings % 2 == 1
}

fn near_outline(x: f32, y: f32, points: &[(f32, f32)], reach: f32) -> bool {
	points.windows(2).any(|edge| {
		let ((x0, y0), (x1, y1)) = (edge[0], edge[1]);
		let (ex, ey) = (x1 - x0, y1 - y0);
		let along = (((x - x0) * ex + (y - y0) * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
		(x - x0 - along * ex).hypot(y - y0 - along * ey) <= reach
	})
}

/// Composite the activity dot over the finished badge. The dot's
/// full extent lies strictly inside the opaque part of the rounded
/// square (see `DOT_*` docs), so plain RGB lerp against the
/// existing pixel is correct — no alpha compositing needed. 1 px
/// linear falloff on both circle edges stands in for AA.
fn draw_status_dot(buf: &mut [u8], status: IconStatus) {
	let (sr, sg, sb) = match status {
		IconStatus::Plain => return,
		IconStatus::Running => RUNNING_RGB,
		IconStatus::Done => DONE_RGB,
	};
	let outer = DOT_R + DOT_RING;
	let y0 = (DOT_CY - outer).floor().max(0.0) as u32;
	let y1 = ((DOT_CY + outer).ceil() as u32).min(SIZE - 1);
	let x0 = (DOT_CX - outer).floor().max(0.0) as u32;
	let x1 = ((DOT_CX + outer).ceil() as u32).min(SIZE - 1);
	for y in y0..=y1 {
		for x in x0..=x1 {
			let fx = x as f32 + 0.5;
			let fy = y as f32 + 0.5;
			let dist = (fx - DOT_CX).hypot(fy - DOT_CY);
			let cov_outer = (outer - dist + 0.5).clamp(0.0, 1.0);
			if cov_outer <= 0.0 {
				continue;
			}
			let cov_inner = (DOT_R - dist + 0.5).clamp(0.0, 1.0);
			let lerp = |a: u8, b: u8, t: f32| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
			let dr = lerp(RING_RGB.0, sr, cov_inner);
			let dg = lerp(RING_RGB.1, sg, cov_inner);
			let db = lerp(RING_RGB.2, sb, cov_inner);
			let idx = ((y * SIZE + x) * 4) as usize;
			buf[idx] = lerp(buf[idx], dr, cov_outer);
			buf[idx + 1] = lerp(buf[idx + 1], dg, cov_outer);
			buf[idx + 2] = lerp(buf[idx + 2], db, cov_outer);
		}
	}
}

/// Pixel dimensions of [`generate_workspace_icon`]'s output.
/// Exposed so callers can hand the right `width` / `height` to
/// `tauri::image::Image::new` without hard-coding the constant
/// in two places.
pub const ICON_SIZE: u32 = SIZE;

/// Render and apply the per-workspace icon to `window`. Logs and
/// swallows any failure — a bad icon shouldn't break window
/// startup or a colour-change roundtrip.
pub fn apply_workspace_icon<R: tauri::Runtime>(
	window: &tauri::WebviewWindow<R>,
	workspace_id: &str,
	override_color: Option<&str>,
	status: IconStatus,
) {
	let rgba = generate_workspace_icon(workspace_id, override_color, status);
	let image = tauri::image::Image::new(&rgba, ICON_SIZE, ICON_SIZE);
	if let Err(err) = window.set_icon(image) {
		tracing::warn!(error = %err, workspace_id = %workspace_id, "failed to set per-workspace window icon");
	}
}

/// Deterministic workspace colour. FNV-1a hash → hue, fixed
/// saturation + lightness chosen to read well against dark and
/// light desktop wallpapers. Two workspaces with the same name
/// (impossible — slugs are unique) would land on the same hue;
/// that's the desired property, not a bug.
fn workspace_colour(workspace_id: &str) -> (u8, u8, u8) {
	const FNV_OFFSET: u64 = 0xcbf29ce484222325;
	const FNV_PRIME: u64 = 0x100000001b3;
	let mut h = FNV_OFFSET;
	for byte in workspace_id.as_bytes() {
		h ^= u64::from(*byte);
		h = h.wrapping_mul(FNV_PRIME);
	}
	let hue = (h % 360) as f32;
	hsl_to_rgb(hue, 0.58, 0.52)
}

fn hsl_to_rgb(h_deg: f32, s: f32, l: f32) -> (u8, u8, u8) {
	// Standard HSL → RGB conversion. `h_deg` in [0, 360).
	let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
	let h_prime = h_deg / 60.0;
	let x = c * (1.0 - ((h_prime % 2.0) - 1.0).abs());
	let (r1, g1, b1) = match h_prime as u32 {
		0 => (c, x, 0.0),
		1 => (x, c, 0.0),
		2 => (0.0, c, x),
		3 => (0.0, x, c),
		4 => (x, 0.0, c),
		_ => (c, 0.0, x),
	};
	let m = l - c / 2.0;
	let to_u8 = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
	(to_u8(r1), to_u8(g1), to_u8(b1))
}

fn rounded_rect_coverage(fx: f32, fy: f32, x0: f32, y0: f32, x1: f32, y1: f32, radius: f32) -> f32 {
	// 3×3 supersample to soften the corner curves. Cheap — the
	// hot loop only runs `SIZE*SIZE = 16_384` times, and 9
	// extra hits-vs-misses per pixel is well below 1 ms total
	// in release.
	let mut hits = 0u32;
	let mut total = 0u32;
	for dy in 0..3 {
		for dx in 0..3 {
			let sx = fx + (dx as f32 - 1.0) * (1.0 / 3.0);
			let sy = fy + (dy as f32 - 1.0) * (1.0 / 3.0);
			if point_in_rounded_rect(sx, sy, x0, y0, x1, y1, radius) {
				hits += 1;
			}
			total += 1;
		}
	}
	hits as f32 / total as f32
}

/// Parse `#rrggbb` / `#rgb` (case-insensitive, optional leading
/// `#`) into an `(r, g, b)` triple. Returns `None` on any
/// formatting issue — callers fall back to the hash-derived
/// colour rather than surfacing a parse error to the user.
fn parse_hex_colour(s: &str) -> Option<(u8, u8, u8)> {
	let hex = s.trim().trim_start_matches('#');
	match hex.len() {
		3 => {
			let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
			let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
			let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
			Some((r * 17, g * 17, b * 17))
		}
		6 => {
			let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
			let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
			let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
			Some((r, g, b))
		}
		_ => None,
	}
}

fn point_in_rounded_rect(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> bool {
	if x < x0 || x > x1 || y < y0 || y > y1 {
		return false;
	}
	// Inside the rectangular interior (not in a corner region).
	if (x >= x0 + r && x <= x1 - r) || (y >= y0 + r && y <= y1 - r) {
		return true;
	}
	// Within a corner region — test against the nearest corner
	// centre.
	let cx = if x < x0 + r { x0 + r } else { x1 - r };
	let cy = if y < y0 + r { y0 + r } else { y1 - r };
	(x - cx).hypot(y - cy) <= r
}

#[cfg(test)]
mod tests {
	use super::*;

	fn pixel(buf: &[u8], x: u32, y: u32) -> (u8, u8, u8, u8) {
		let idx = ((y * SIZE + x) * 4) as usize;
		(buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3])
	}

	#[test]
	fn status_dot_paints_inside_the_opaque_badge() {
		let plain = generate_workspace_icon("ws", None, IconStatus::Plain);
		let running = generate_workspace_icon("ws", None, IconStatus::Running);
		assert_ne!(plain, running, "running overlay must change the icon");

		// Dot centre carries the status colour, fully opaque.
		let (r, g, b, a) = pixel(&running, DOT_CX as u32, DOT_CY as u32);
		assert_eq!((r, g, b), RUNNING_RGB);
		assert_eq!(a, 255);

		// The ring's farthest extents still sit on opaque badge
		// pixels — the dot must never bleed into the transparent
		// corner outside the rounded square.
		let outer = (DOT_R + DOT_RING) as u32;
		for (x, y) in [
			(DOT_CX as u32 + outer, DOT_CY as u32),
			(DOT_CX as u32, DOT_CY as u32 + outer),
		] {
			let (.., a) = pixel(&plain, x, y);
			assert_eq!(a, 255, "badge must be opaque under the dot at ({x}, {y})");
		}
	}

	#[test]
	fn done_dot_differs_from_running() {
		let running = generate_workspace_icon("ws", None, IconStatus::Running);
		let done = generate_workspace_icon("ws", None, IconStatus::Done);
		assert_ne!(running, done);
		let idx = ((DOT_CY as u32 * SIZE + DOT_CX as u32) * 4) as usize;
		assert_eq!((done[idx], done[idx + 1], done[idx + 2]), DONE_RGB);
	}
}
