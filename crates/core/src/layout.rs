//! Shared screen layout (ADR-0006): every device writes only its own screens into the
//! common arrangement; the highest Lamport version wins.

use bridge_protocol::DeviceId;
use bridge_protocol::control::{LayoutUpdate, MAX_SCREENS, RectMm, ScreenPlacement};

/// A monitor as the local OS reports it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LocalScreen {
    pub id: u32,
    pub px_w: u32,
    pub px_h: u32,
    pub origin_x: i32,
    pub origin_y: i32,
    /// OS scale factor × 1000 (1000 = 100 %).
    pub scale_permille: u32,
    /// Physical size from EDID, when the OS knows it.
    pub size_mm: Option<(f64, f64)>,
}

/// Matches a monitor's physical `(w_mm, h_mm)` (which EDID/RandR often report in native
/// landscape orientation) to the active pixel orientation `(px_w, px_h)`.
pub fn orient_size_mm(w_mm: f64, h_mm: f64, px_w: u32, px_h: u32) -> (f64, f64) {
    let px_portrait = px_h > px_w;
    let px_landscape = px_w > px_h;
    let mm_portrait = h_mm > w_mm;
    let mm_landscape = w_mm > h_mm;
    if (px_portrait && mm_landscape) || (px_landscape && mm_portrait) {
        (h_mm, w_mm)
    } else {
        (w_mm, h_mm)
    }
}

impl LocalScreen {
    /// Physical size oriented to match `(px_w, px_h)`; without EDID assume 96 dpi at 100 % scale.
    pub fn size_mm(&self) -> (f64, f64) {
        if let Some((w, h)) = self.size_mm.filter(|(w, h)| *w > 1.0 && *h > 1.0) {
            return orient_size_mm(w, h, self.px_w, self.px_h);
        }
        let dpi = 96.0 * f64::from(self.scale_permille.clamp(250, 8000)) / 1000.0;
        let mm = |px: u32| f64::from(px) / dpi * 25.4;
        (mm(self.px_w), mm(self.px_h))
    }
}

const SEAM_TOLERANCE_PX: i64 = 2;

fn orientation_matches(rect: RectMm, px_w: u32, px_h: u32) -> bool {
    if px_w == px_h {
        return true;
    }
    !((px_w > px_h && rect.w < rect.h) || (px_h > px_w && rect.w > rect.h))
}

#[derive(Clone, Copy)]
struct AxisSpan {
    pos_mm: f64,
    len_mm: f64,
    start_px: i64,
    end_px: i64,
    px_len: u32,
}

fn align_perpendicular(a: AxisSpan, b: AxisSpan) -> f64 {
    if (b.start_px - a.start_px).abs() <= SEAM_TOLERANCE_PX {
        return a.pos_mm;
    }
    if (b.end_px - a.end_px).abs() <= SEAM_TOLERANCE_PX {
        return a.pos_mm + a.len_mm - b.len_mm;
    }
    let overlap_lo = a.start_px.max(b.start_px);
    let overlap_hi = a.end_px.min(b.end_px);
    let mid_px = (overlap_lo + overlap_hi) as f64 / 2.0;
    let ppmm_a = f64::from(a.px_len.max(1)) / a.len_mm;
    let ppmm_b = f64::from(b.px_len.max(1)) / b.len_mm;
    a.pos_mm + (mid_px - a.start_px as f64) / ppmm_a - (mid_px - b.start_px as f64) / ppmm_b
}

/// Computes physical `RectMm` positions for all monitors of a single device, preserving
/// exact edge contact (zero gap, zero overlap) for OS-adjacent screens even when monitors
/// differ in orientation (landscape + portrait), physical size, or DPI.
fn place_device_screens(screens: &[LocalScreen]) -> Vec<RectMm> {
    if screens.is_empty() {
        return Vec::new();
    }
    let sizes: Vec<(f64, f64)> = screens
        .iter()
        .map(|l| {
            let (w, h) = l.size_mm();
            (w.clamp(0.01, 10_000.0), h.clamp(0.01, 10_000.0))
        })
        .collect();

    let root_idx = screens
        .iter()
        .position(|s| s.origin_x == 0 && s.origin_y == 0)
        .unwrap_or_else(|| {
            screens
                .iter()
                .enumerate()
                .min_by_key(|(_, s)| (s.origin_x, s.origin_y))
                .map(|(i, _)| i)
                .unwrap_or(0)
        });

    let mut placed: Vec<Option<RectMm>> = vec![None; screens.len()];
    placed[root_idx] = Some(RectMm {
        x: 0.0,
        y: 0.0,
        w: sizes[root_idx].0,
        h: sizes[root_idx].1,
    });

    let mut queue = std::collections::VecDeque::from([root_idx]);
    while let Some(a_idx) = queue.pop_front() {
        let Some(ra) = placed[a_idx] else { continue };
        let a = &screens[a_idx];
        let ax0 = i64::from(a.origin_x);
        let ay0 = i64::from(a.origin_y);
        let ax1 = ax0 + i64::from(a.px_w.max(1));
        let ay1 = ay0 + i64::from(a.px_h.max(1));

        for b_idx in 0..screens.len() {
            if placed[b_idx].is_some() {
                continue;
            }
            let b = &screens[b_idx];
            let (bw, bh) = sizes[b_idx];
            let bx0 = i64::from(b.origin_x);
            let by0 = i64::from(b.origin_y);
            let bx1 = bx0 + i64::from(b.px_w.max(1));
            let by1 = by0 + i64::from(b.px_h.max(1));

            let v_overlap = ay0.max(by0) < ay1.min(by1);
            let h_overlap = ax0.max(bx0) < ax1.min(bx1);
            let ay = AxisSpan {
                pos_mm: ra.y,
                len_mm: ra.h,
                start_px: ay0,
                end_px: ay1,
                px_len: a.px_h,
            };
            let by = AxisSpan {
                pos_mm: 0.0,
                len_mm: bh,
                start_px: by0,
                end_px: by1,
                px_len: b.px_h,
            };
            let ax = AxisSpan {
                pos_mm: ra.x,
                len_mm: ra.w,
                start_px: ax0,
                end_px: ax1,
                px_len: a.px_w,
            };
            let bx = AxisSpan {
                pos_mm: 0.0,
                len_mm: bw,
                start_px: bx0,
                end_px: bx1,
                px_len: b.px_w,
            };

            let pos = if v_overlap && (bx0 - ax1).abs() <= SEAM_TOLERANCE_PX {
                Some((ra.x + ra.w, align_perpendicular(ay, by)))
            } else if v_overlap && (bx1 - ax0).abs() <= SEAM_TOLERANCE_PX {
                Some((ra.x - bw, align_perpendicular(ay, by)))
            } else if h_overlap && (by0 - ay1).abs() <= SEAM_TOLERANCE_PX {
                Some((align_perpendicular(ax, bx), ra.y + ra.h))
            } else if h_overlap && (by1 - ay0).abs() <= SEAM_TOLERANCE_PX {
                Some((align_perpendicular(ax, bx), ra.y - bh))
            } else {
                None
            };

            if let Some((x, y)) = pos {
                placed[b_idx] = Some(RectMm { x, y, w: bw, h: bh });
                queue.push_back(b_idx);
            }
        }
    }

    // Fallback for any disconnected monitor (e.g. diagonal corner-only touch): place relative to
    // the root monitor using the root's pixel density rather than the screen's own density.
    let root = &screens[root_idx];
    let root_ppmm_x = f64::from(root.px_w.max(1)) / sizes[root_idx].0;
    let root_ppmm_y = f64::from(root.px_h.max(1)) / sizes[root_idx].1;
    placed
        .into_iter()
        .enumerate()
        .map(|(i, slot)| {
            slot.unwrap_or_else(|| {
                let b = &screens[i];
                let (bw, bh) = sizes[i];
                RectMm {
                    x: f64::from(b.origin_x - root.origin_x) / root_ppmm_x,
                    y: f64::from(b.origin_y - root.origin_y) / root_ppmm_y,
                    w: bw,
                    h: bh,
                }
            })
        })
        .collect()
}

/// Places `screens` (this device's monitors) into `current`, keeping positions the user
/// already set and putting a new device to the right of everything else.
pub(crate) fn with_own_screens(
    current: Option<&LayoutUpdate>,
    me: DeviceId,
    screens: &[LocalScreen],
) -> Vec<ScreenPlacement> {
    let all: Vec<ScreenPlacement> = current.map(|l| l.screens.to_vec()).unwrap_or_default();
    let (own, mut others): (Vec<_>, Vec<_>) = all.into_iter().partition(|s| s.device == me);

    let limited: Vec<LocalScreen> = screens.iter().take(MAX_SCREENS).copied().collect();

    // Keep the existing arrangement verbatim when every screen's geometry, OS origin, scale
    // and portrait/landscape orientation still match (preserving user-dragged placements and
    // manual physical-size edits).
    let unchanged = !limited.is_empty()
        && own.len() == limited.len()
        && limited.iter().all(|l| {
            let scale = l.scale_permille.clamp(250, 8000);
            let px_w = l.px_w.clamp(1, 65_535);
            let px_h = l.px_h.clamp(1, 65_535);
            own.iter().any(|prev| {
                prev.screen == l.id
                    && prev.px_width == px_w
                    && prev.px_height == px_h
                    && prev.origin_x == l.origin_x
                    && prev.origin_y == l.origin_y
                    && prev.scale_permille == scale
                    && orientation_matches(prev.rect_mm, px_w, px_h)
            })
        });

    let mut mine: Vec<ScreenPlacement> = if unchanged {
        own
    } else if limited.is_empty() {
        Vec::new()
    } else {
        let rects = place_device_screens(&limited);
        let min_x = rects.iter().map(|r| r.x).fold(f64::INFINITY, f64::min);
        let min_y = rects.iter().map(|r| r.y).fold(f64::INFINITY, f64::min);

        let anchor = if !own.is_empty() {
            let prev_min_x = own
                .iter()
                .map(|s| s.rect_mm.x)
                .fold(f64::INFINITY, f64::min);
            let prev_min_y = own
                .iter()
                .map(|s| s.rect_mm.y)
                .fold(f64::INFINITY, f64::min);
            (prev_min_x, prev_min_y)
        } else {
            let right = others
                .iter()
                .map(|s| s.rect_mm.x + s.rect_mm.w)
                .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x))));
            let top = others
                .iter()
                .map(|s| s.rect_mm.y)
                .fold(None, |m: Option<f64>, y| Some(m.map_or(y, |m| m.min(y))));
            (right.unwrap_or(0.0), top.unwrap_or(0.0))
        };

        let dx = anchor.0 - min_x;
        let dy = anchor.1 - min_y;

        limited
            .iter()
            .zip(rects)
            .map(|(l, r)| ScreenPlacement {
                device: me,
                screen: l.id,
                px_width: l.px_w.clamp(1, 65_535),
                px_height: l.px_h.clamp(1, 65_535),
                origin_x: l.origin_x,
                origin_y: l.origin_y,
                scale_permille: l.scale_permille.clamp(250, 8000),
                rect_mm: RectMm {
                    x: r.x + dx,
                    y: r.y + dy,
                    w: r.w,
                    h: r.h,
                },
            })
            .collect()
    };

    others.truncate(MAX_SCREENS.saturating_sub(mine.len()));
    others.append(&mut mine);
    others.sort_by(|a, b| a.device.cmp(&b.device).then(a.screen.cmp(&b.screen)));
    others
}

#[cfg(test)]
mod tests {
    use super::*;
    use bridge_protocol::BoundedVec;
    use bridge_protocol::control::LayoutVersion;

    fn local(id: u32, px: (u32, u32), origin: (i32, i32)) -> LocalScreen {
        LocalScreen {
            id,
            px_w: px.0,
            px_h: px.1,
            origin_x: origin.0,
            origin_y: origin.1,
            scale_permille: 1000,
            size_mm: None,
        }
    }

    fn update(screens: Vec<ScreenPlacement>) -> LayoutUpdate {
        LayoutUpdate {
            version: LayoutVersion {
                counter: 1,
                device: DeviceId([0; 32]),
            },
            screens: BoundedVec::try_from_vec(screens).unwrap(),
        }
    }

    #[test]
    fn first_device_starts_at_origin_and_second_goes_to_the_right() {
        let a = DeviceId([1; 32]);
        let b = DeviceId([2; 32]);
        let la = with_own_screens(
            None,
            a,
            &[
                local(0, (1920, 1080), (0, 0)),
                local(1, (1920, 1080), (1920, 0)),
            ],
        );
        assert_eq!(la.len(), 2);
        assert_eq!(la[0].rect_mm.x, 0.0);
        let w = la[0].rect_mm.w;
        assert!((w - 1920.0 / 96.0 * 25.4).abs() < 1e-9, "96 dpi assumption");
        assert!(
            (la[1].rect_mm.x - w).abs() < 1e-9,
            "second monitor follows the OS arrangement"
        );

        let lb = with_own_screens(
            Some(&update(la.clone())),
            b,
            &[local(0, (2560, 1600), (0, 0))],
        );
        assert_eq!(lb.len(), 3);
        let bs = lb.iter().find(|s| s.device == b).unwrap();
        assert!(
            (bs.rect_mm.x - 2.0 * w).abs() < 1e-9,
            "new device to the right"
        );
    }

    #[test]
    fn user_positions_survive_and_changed_screens_are_rebuilt() {
        let a = DeviceId([1; 32]);
        let mut placed = with_own_screens(None, a, &[local(0, (1920, 1080), (0, 0))]);
        placed[0].rect_mm.x = 123.0;
        placed[0].rect_mm.y = -40.0;
        let same = with_own_screens(
            Some(&update(placed.clone())),
            a,
            &[local(0, (1920, 1080), (0, 0))],
        );
        assert_eq!(same, placed, "nothing changed");
        let resized = with_own_screens(
            Some(&update(placed.clone())),
            a,
            &[local(0, (3840, 2160), (0, 0))],
        );
        assert_eq!(resized[0].px_width, 3840);
        assert!(
            (resized[0].rect_mm.x - 123.0).abs() < 1e-9,
            "anchored where the user put it"
        );
        let gone = with_own_screens(Some(&update(placed)), a, &[]);
        assert!(gone.is_empty());
    }

    #[test]
    fn edid_size_wins_over_dpi_guess() {
        let mut s = local(0, (3840, 2160), (0, 0));
        s.size_mm = Some((597.0, 336.0));
        assert_eq!(s.size_mm(), (597.0, 336.0));
        s.size_mm = Some((0.0, 0.0));
        s.scale_permille = 2000;
        let (w, _) = s.size_mm();
        assert!((w - 3840.0 / 192.0 * 25.4).abs() < 1e-9);
    }

    #[test]
    fn portrait_edid_is_rotated_to_match_vertical_pixels() {
        let mut vertical = local(1, (1080, 1920), (2560, -240));
        // Windows EDID always reports the native landscape panel dimensions.
        vertical.size_mm = Some((530.0, 298.0));
        assert_eq!(vertical.size_mm(), (298.0, 530.0));

        // Already-portrait dimensions stay unchanged.
        vertical.size_mm = Some((298.0, 530.0));
        assert_eq!(vertical.size_mm(), (298.0, 530.0));

        // Square monitor stays unchanged.
        assert_eq!(orient_size_mm(400.0, 300.0, 1080, 1080), (400.0, 300.0));
    }

    #[test]
    fn horizontal_and_right_vertical_monitors_touch_without_gap_or_overlap() {
        let pc1 = DeviceId([1; 32]);
        let pc2 = DeviceId([2; 32]);
        let mut pc1_screen = local(0, (1920, 1080), (0, 0));
        pc1_screen.size_mm = Some((345.0, 194.0));
        let l1 = with_own_screens(None, pc1, &[pc1_screen]);

        // Second PC: 27" landscape left + 24" portrait right (unrotated EDID, centered vertically).
        let mut horiz = local(0, (2560, 1440), (0, 0));
        horiz.size_mm = Some((597.0, 336.0));
        let mut vert = local(1, (1080, 1920), (2560, -240));
        vert.size_mm = Some((530.0, 298.0));

        let l2 = with_own_screens(Some(&update(l1)), pc2, &[horiz, vert]);
        let s0 = l2
            .iter()
            .find(|s| s.device == pc2 && s.screen == 0)
            .unwrap();
        let s1 = l2
            .iter()
            .find(|s| s.device == pc2 && s.screen == 1)
            .unwrap();

        // Orientation matches physical monitors: s0 wide, s1 tall.
        assert_eq!((s0.rect_mm.w, s0.rect_mm.h), (597.0, 336.0));
        assert_eq!((s1.rect_mm.w, s1.rect_mm.h), (298.0, 530.0));

        // Zero gap and zero overlap between PC2's horizontal and vertical monitors.
        assert!(
            ((s0.rect_mm.x + s0.rect_mm.w) - s1.rect_mm.x).abs() < 1e-9,
            "s0 right={} vs s1 left={}",
            s0.rect_mm.x + s0.rect_mm.w,
            s1.rect_mm.x
        );

        // PC2 starts cleanly to the right of PC1 (345 mm) without overlapping PC1.
        let pc2_min_x = s0.rect_mm.x.min(s1.rect_mm.x);
        let pc2_min_y = s0.rect_mm.y.min(s1.rect_mm.y);
        assert!((pc2_min_x - 345.0).abs() < 1e-9, "pc2_min_x={pc2_min_x}");
        assert!((pc2_min_y - 0.0).abs() < 1e-9, "pc2_min_y={pc2_min_y}");

        // Vertical centers of s0 and s1 match (centered at y = 265 mm).
        let c0 = s0.rect_mm.y + s0.rect_mm.h / 2.0;
        let c1 = s1.rect_mm.y + s1.rect_mm.h / 2.0;
        assert!((c0 - c1).abs() < 1e-6, "centers c0={c0} vs c1={c1}");
    }

    #[test]
    fn heals_legacy_crooked_portrait_layout_and_tracks_os_origin_changes() {
        let pc2 = DeviceId([2; 32]);
        let mut horiz = local(0, (1920, 1080), (0, 0));
        horiz.size_mm = Some((530.0, 298.0));
        let mut vert = local(1, (1080, 1920), (1920, -420));
        vert.size_mm = Some((530.0, 298.0));

        // Simulate legacy broken layout where portrait screen had landscape rect_mm (530x298).
        let mut broken = with_own_screens(None, pc2, &[horiz, vert]);
        broken[1].rect_mm.w = 530.0;
        broken[1].rect_mm.h = 298.0;

        let healed = with_own_screens(Some(&update(broken)), pc2, &[horiz, vert]);
        assert_eq!((healed[1].rect_mm.w, healed[1].rect_mm.h), (298.0, 530.0));
        assert!(((healed[0].rect_mm.x + healed[0].rect_mm.w) - healed[1].rect_mm.x).abs() < 1e-9);

        // Moving the vertical monitor to bottom-aligned in OS Display Settings rebuilds cleanly.
        vert.origin_y = -840;
        let bottom = with_own_screens(Some(&update(healed)), pc2, &[horiz, vert]);
        let b0 = bottom[0].rect_mm.y + bottom[0].rect_mm.h;
        let b1 = bottom[1].rect_mm.y + bottom[1].rect_mm.h;
        assert!((b0 - b1).abs() < 1e-6, "bottoms b0={b0} vs b1={b1}");
    }

    #[test]
    fn handles_left_negative_origin_vertical_stack_and_disconnected_screens() {
        let a = DeviceId([3; 32]);
        let b = DeviceId([4; 32]);
        let base = with_own_screens(None, a, &[local(0, (1920, 1080), (0, 0))]);
        let base_right = base[0].rect_mm.x + base[0].rect_mm.w;

        // Secondary PC has left monitor at negative origin_x, top monitor above primary, and detached display.
        let screens = [
            local(0, (1080, 1920), (-1080, 0)),
            local(1, (1920, 1080), (0, 0)),
            local(2, (1920, 1080), (0, -1080)),
            local(3, (1280, 720), (3000, 2000)),
        ];
        let placed = with_own_screens(Some(&update(base)), b, &screens);
        let bs: Vec<_> = placed.iter().filter(|s| s.device == b).collect();
        let min_x = bs.iter().map(|s| s.rect_mm.x).fold(f64::INFINITY, f64::min);
        assert!(
            (min_x - base_right).abs() < 1e-6,
            "negative origin_x must not overlap previous device: min_x={min_x} vs base_right={base_right}"
        );
        // Left monitor right edge touches primary left edge; top monitor bottom touches primary top.
        assert!(((bs[0].rect_mm.x + bs[0].rect_mm.w) - bs[1].rect_mm.x).abs() < 1e-6);
        assert!(((bs[2].rect_mm.y + bs[2].rect_mm.h) - bs[1].rect_mm.y).abs() < 1e-6);
        assert!(bs[3].rect_mm.x > bs[1].rect_mm.x);
    }
}
