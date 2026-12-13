use serde::{Deserialize, Serialize};

/// All 14 Control Center tiles in BrimDeck's exact default order (`ControlGrid.Tiles`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ControlTileKind {
    Music,
    Wifi,
    Bluetooth,
    Brightness,
    Volume,
    Devices,
    Airplane,
    Hotspot,
    Projection,
    DarkMode,
    KeepAwake,
    Microphone,
    PowerMode,
    ScreenTimeout,
}

impl ControlTileKind {
    pub const ALL: [ControlTileKind; 14] = [
        ControlTileKind::Music,
        ControlTileKind::Wifi,
        ControlTileKind::Bluetooth,
        ControlTileKind::Brightness,
        ControlTileKind::Volume,
        ControlTileKind::Devices,
        ControlTileKind::Airplane,
        ControlTileKind::Hotspot,
        ControlTileKind::Projection,
        ControlTileKind::DarkMode,
        ControlTileKind::KeepAwake,
        ControlTileKind::Microphone,
        ControlTileKind::PowerMode,
        ControlTileKind::ScreenTimeout,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ControlTileKind::Music => "音乐",
            ControlTileKind::Wifi => "WLAN",
            ControlTileKind::Bluetooth => "蓝牙",
            ControlTileKind::Brightness => "亮度",
            ControlTileKind::Volume => "音量",
            ControlTileKind::Devices => "设备电量",
            ControlTileKind::Airplane => "飞行模式",
            ControlTileKind::Hotspot => "移动热点",
            ControlTileKind::Projection => "投影",
            ControlTileKind::DarkMode => "深色模式",
            ControlTileKind::KeepAwake => "保持唤醒",
            ControlTileKind::Microphone => "麦克风",
            ControlTileKind::PowerMode => "运行模式",
            ControlTileKind::ScreenTimeout => "自动息屏",
        }
    }

    pub fn span(self) -> (usize, usize) {
        match self {
            ControlTileKind::Music => (2, 2),
            ControlTileKind::Devices => (4, 2),
            ControlTileKind::Wifi | ControlTileKind::Bluetooth => (2, 1),
            ControlTileKind::Brightness | ControlTileKind::Volume => (1, 2),
            ControlTileKind::PowerMode => (3, 1),
            _ => (1, 1),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlTileChoice {
    pub kind: ControlTileKind,
    pub visible: bool,
}

impl ControlTileChoice {
    pub fn default_list() -> Vec<Self> {
        ControlTileKind::ALL
            .into_iter()
            .map(|kind| Self {
                kind,
                visible: true,
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlPlacement {
    pub kind: ControlTileKind,
    pub column: usize,
    pub row: usize,
    pub width: usize,
    pub height: usize,
}

impl ControlTileKind {
    /// BrimDeck `ControlGrid.Span` default cell for the untouched default order.
    pub fn default_cell(self) -> (usize, usize) {
        match self {
            ControlTileKind::Music => (0, 0),
            ControlTileKind::Wifi => (2, 0),
            ControlTileKind::Bluetooth => (2, 1),
            ControlTileKind::Brightness => (4, 0),
            ControlTileKind::Volume => (5, 0),
            ControlTileKind::Devices => (6, 0),
            ControlTileKind::Airplane => (0, 2),
            ControlTileKind::Hotspot => (1, 2),
            ControlTileKind::Projection => (2, 2),
            ControlTileKind::DarkMode => (3, 2),
            ControlTileKind::KeepAwake => (4, 2),
            ControlTileKind::Microphone => (5, 2),
            ControlTileKind::PowerMode => (6, 2),
            ControlTileKind::ScreenTimeout => (9, 2),
        }
    }
}

/// BrimDeck `ControlGrid.MusicPlaces`, in room DIPs.
#[derive(Debug, Clone, Copy)]
pub struct MusicTileLayout {
    pub pad: f32,
    pub cover_size: f32,
    pub output: (f32, f32, f32, f32),
    pub buttons: [(f32, f32, f32, f32); 5],
}

/// Exact port of BrimDeck `ControlGrid` (`10 × 3`, `64 × 70` cells, `10` gap, radius `23`).
/// Cells keep one size; only a room too small for the grid scales the whole grid down.
#[derive(Debug, Clone, Copy)]
pub struct ControlGrid {
    pub scale: f32,
    pub cell_width: f32,
    pub cell_height: f32,
    pub gap: f32,
    pub radius: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

impl ControlGrid {
    pub const COLUMNS: usize = 10;
    pub const ROWS: usize = 3;
    pub const CELL_WIDTH: f32 = 64.0;
    pub const CELL_HEIGHT: f32 = 70.0;
    pub const GAP: f32 = 10.0;
    pub const GRID_WIDTH: f32 = 730.0;
    pub const GRID_HEIGHT: f32 = 230.0;
    pub const PANEL_WIDTH: f32 = 800.0;
    pub const PANEL_HEIGHT: f32 = 300.0;

    /// `Math.Round(Math.Min(CellWidth, CellHeight) * .36)` = 23
    pub fn base_radius() -> f32 {
        (Self::CELL_WIDTH.min(Self::CELL_HEIGHT) * 0.36).round()
    }

    pub fn for_room(
        room_w: f32,
        room_h: f32,
        choices: &[ControlTileChoice],
    ) -> (Self, Vec<ControlPlacement>) {
        let order: Vec<ControlTileKind> = choices
            .iter()
            .filter(|c| c.visible)
            .map(|c| c.kind)
            .collect();
        let placements = Self::pack(&order);
        let is_default = order.as_slice() == ControlTileKind::ALL.as_slice();
        let (content_w, content_h) = if is_default {
            (Self::GRID_WIDTH, Self::GRID_HEIGHT)
        } else if placements.is_empty() {
            (1.0, 1.0)
        } else {
            let cols = placements
                .iter()
                .map(|p| p.column + p.width)
                .max()
                .unwrap_or(1);
            let rows = placements
                .iter()
                .map(|p| p.row + p.height)
                .max()
                .unwrap_or(1);
            (
                cols as f32 * (Self::CELL_WIDTH + Self::GAP) - Self::GAP,
                rows as f32 * (Self::CELL_HEIGHT + Self::GAP) - Self::GAP,
            )
        };
        let width = room_w.max(1.0);
        let height = room_h.max(1.0);
        let scale = 1.0_f32.min((width / content_w).min(height / content_h));
        let w = width / scale;
        let h = height / scale;
        let gx = ((w - content_w) / 2.0).max(0.0).round_ties_even();
        let gy = ((h - content_h) / 2.0).max(0.0).round_ties_even();
        (
            Self {
                scale,
                cell_width: Self::CELL_WIDTH * scale,
                cell_height: Self::CELL_HEIGHT * scale,
                gap: Self::GAP * scale,
                radius: Self::base_radius() * scale,
                offset_x: gx * scale,
                offset_y: gy * scale,
            },
            placements,
        )
    }

    pub fn bounds(&self, p: &ControlPlacement) -> (f32, f32, f32, f32) {
        let x = self.offset_x + p.column as f32 * (self.cell_width + self.gap);
        let y = self.offset_y + p.row as f32 * (self.cell_height + self.gap);
        let w = p.width as f32 * self.cell_width + p.width.saturating_sub(1) as f32 * self.gap;
        let h = p.height as f32 * self.cell_height + p.height.saturating_sub(1) as f32 * self.gap;
        (x, y, w, h)
    }

    /// BrimDeck `PlaceMusic()` evaluated in the grid's own DIPs, then mapped by `scale`.
    pub fn place_music(&self, tile: (f32, f32, f32, f32)) -> MusicTileLayout {
        let s = self.scale.max(0.01);
        let (x, y, width, height) = (tile.0 / s, tile.1 / s, tile.2 / s, tile.3 / s);
        let pad = (height * 0.075).clamp(9.0, 15.0).round_ties_even();
        let button = ((width - 2.0 * pad) / 5.0).clamp(22.0, 40.0).floor();
        let cover = (height * 0.31).clamp(36.0, 64.0).round_ties_even();
        let output = (cover * 0.62).clamp(24.0, 36.0).round_ties_even();
        let row = y + height - pad - button;
        let step = (width - 2.0 * pad - button) / 4.0;
        let mut buttons = [(0.0, 0.0, 0.0, 0.0); 5];
        for (i, b) in buttons.iter_mut().enumerate() {
            *b = (
                (x + pad + i as f32 * step).round_ties_even() * s,
                row * s,
                button * s,
                button * s,
            );
        }
        MusicTileLayout {
            pad: pad * s,
            cover_size: cover * s,
            output: (
                (x + width - pad - output) * s,
                (y + pad) * s,
                output * s,
                output * s,
            ),
            buttons,
        }
    }

    pub fn pack(order: &[ControlTileKind]) -> Vec<ControlPlacement> {
        let mut seen: Vec<ControlTileKind> = Vec::with_capacity(order.len());
        for &k in order {
            if !seen.contains(&k) {
                seen.push(k);
            }
        }
        if seen.as_slice() == ControlTileKind::ALL.as_slice() {
            return seen
                .iter()
                .map(|&kind| {
                    let (column, row) = kind.default_cell();
                    let (width, height) = kind.span();
                    ControlPlacement {
                        kind,
                        column,
                        row,
                        width,
                        height,
                    }
                })
                .collect();
        }
        if seen.is_empty() {
            return Vec::new();
        }
        if let Some(fitted) = Self::fit_three_rows(&seen) {
            return fitted;
        }

        // Dense, deterministic first-fit fallback (more than three rows).
        let mut taken: Vec<[bool; Self::COLUMNS]> = Vec::new();
        let mut result = Vec::with_capacity(seen.len());
        for kind in seen {
            let (w, h) = kind.span();
            let mut row = 0usize;
            'search: loop {
                while taken.len() < row + h {
                    taken.push([false; Self::COLUMNS]);
                }
                for col in 0..=(Self::COLUMNS - w) {
                    let free = (0..h).all(|dy| (0..w).all(|dx| !taken[row + dy][col + dx]));
                    if free {
                        for dy in 0..h {
                            for dx in 0..w {
                                taken[row + dy][col + dx] = true;
                            }
                        }
                        result.push(ControlPlacement {
                            kind,
                            column: col,
                            row,
                            width: w,
                            height: h,
                        });
                        break 'search;
                    }
                }
                row += 1;
            }
        }
        result
    }

    /// BrimDeck `FitThreeRows`: backtracking over candidate positions in the user's order, with a
    /// look-ahead that prunes any placement leaving a later tile nowhere to go, and a memo of failed states.
    fn fit_three_rows(order: &[ControlTileKind]) -> Option<Vec<ControlPlacement>> {
        let candidates: Vec<Vec<(u32, ControlPlacement)>> = order
            .iter()
            .map(|&kind| {
                let (w, h) = kind.span();
                let mut out = Vec::new();
                for y in 0..=(Self::ROWS - h) {
                    for x in 0..=(Self::COLUMNS - w) {
                        let mut mask = 0u32;
                        for yy in y..y + h {
                            for xx in x..x + w {
                                mask |= 1u32 << (yy * Self::COLUMNS + xx);
                            }
                        }
                        out.push((
                            mask,
                            ControlPlacement {
                                kind,
                                column: x,
                                row: y,
                                width: w,
                                height: h,
                            },
                        ));
                    }
                }
                out
            })
            .collect();

        struct Ctx<'a> {
            candidates: &'a [Vec<(u32, ControlPlacement)>],
            result: Vec<ControlPlacement>,
            failed: std::collections::HashSet<(usize, u32)>,
            visits: u32,
        }

        fn fit(ctx: &mut Ctx<'_>, index: usize, occupied: u32) -> bool {
            if index == ctx.candidates.len() {
                return true;
            }
            ctx.visits += 1;
            if ctx.visits > 50_000 || ctx.failed.contains(&(index, occupied)) {
                return false;
            }
            for ci in 0..ctx.candidates[index].len() {
                let (mask, place) = ctx.candidates[index][ci];
                if occupied & mask != 0 {
                    continue;
                }
                let next = occupied | mask;
                let dead_end = ctx.candidates[index + 1..]
                    .iter()
                    .any(|rest| !rest.iter().any(|(m, _)| m & next == 0));
                if dead_end {
                    continue;
                }
                ctx.result[index] = place;
                if fit(ctx, index + 1, next) {
                    return true;
                }
            }
            ctx.failed.insert((index, occupied));
            false
        }

        let placeholder = candidates.first()?.first()?.1;
        let mut ctx = Ctx {
            candidates: &candidates,
            result: vec![placeholder; order.len()],
            failed: std::collections::HashSet::new(),
            visits: 0,
        };
        if fit(&mut ctx, 0, 0) {
            Some(ctx.result)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_pack_matches_brimdeck_10x3_layout() {
        let placed = ControlGrid::pack(&ControlTileKind::ALL);
        assert_eq!(placed.len(), 14);
        for p in &placed {
            assert_eq!((p.column, p.row), p.kind.default_cell());
        }
    }

    #[test]
    fn default_grid_is_unscaled_inside_controls_body() {
        let (grid, _) = ControlGrid::for_room(772.0, 244.0, &ControlTileChoice::default_list());
        assert_eq!(grid.scale, 1.0);
        assert_eq!(grid.radius, 23.0);
        assert_eq!(grid.offset_x, 21.0);
        assert_eq!(grid.offset_y, 7.0);
    }

    #[test]
    fn music_places_match_brimdeck() {
        let (grid, placed) =
            ControlGrid::for_room(730.0, 230.0, &ControlTileChoice::default_list());
        let m = placed
            .iter()
            .find(|p| p.kind == ControlTileKind::Music)
            .unwrap();
        let ml = grid.place_music(grid.bounds(m));
        assert_eq!(ml.pad, 11.0);
        assert_eq!(ml.cover_size, 46.0);
        assert_eq!(ml.output.2, 29.0);
        assert_eq!(ml.buttons[0].2, 23.0);
    }

    #[test]
    fn hiding_tiles_packs_without_overlap() {
        let mut choices = ControlTileChoice::default_list();
        choices[0].visible = false; // hide Music
        choices[5].visible = false; // hide Devices
        let (_grid, placed) = ControlGrid::for_room(752.0, 230.0, &choices);
        assert_eq!(placed.len(), 12);
        let mut mask = 0u64;
        for p in placed {
            for dy in 0..p.height {
                for dx in 0..p.width {
                    let bit = 1u64 << ((p.row + dy) * 10 + p.column + dx);
                    assert_eq!(mask & bit, 0, "overlapping tiles!");
                    mask |= bit;
                }
            }
        }
    }

    #[test]
    fn controls_default_and_minimum_sizes_keep_identical_tiles() {
        for (w, h) in [(772.0, 244.0), (752.0, 234.0), (796.0, 304.0)] {
            let (grid, placed) = ControlGrid::for_room(w, h, &ControlTileChoice::default_list());
            assert_eq!(grid.scale, 1.0);
            for p in placed {
                let (x, y, tw, th) = grid.bounds(&p);
                assert!(x >= 0.0 && y >= 0.0 && x + tw <= w && y + th <= h);
            }
        }
    }

    #[test]
    fn reordered_tiles_fit_inside_three_rows_without_overlap() {
        let mut order = ControlTileKind::ALL;
        for i in 1..order.len() {
            order.swap(0, i);
            let placed = ControlGrid::pack(&order);
            let mut mask = 0u32;
            assert_eq!(placed.len(), order.len());
            for p in &placed {
                assert!(
                    p.column + p.width <= 10 && p.row + p.height <= 3,
                    "out of bounds: {p:?}"
                );
                for y in p.row..p.row + p.height {
                    for x in p.column..p.column + p.width {
                        let bit = 1 << (y * 10 + x);
                        assert_eq!(mask & bit, 0);
                        mask |= bit;
                    }
                }
            }
            order.swap(0, i);
        }
    }
}
