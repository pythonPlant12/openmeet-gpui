//! Places participant tiles on the stage, like the web client's grid and speaker views (`VideoGrid.vue`,
//! `lib/meeting-layout.ts`).

use gpui_kit::{Bounds, Pixels, point, size};

/// The aspect ratio of a camera tile.
const TILE_ASPECT: f32 = 16. / 9.;

/// Returns one cell per tile, in tile order, for `count` tiles inside `area`.
///
/// It picks the column count that gives the largest 16:9 tiles, then centers the grid in `area`. The last row is
/// centered too, so an odd tile out sits in the middle, as it does on the web.
pub fn grid(area: Bounds<Pixels>, count: usize, gap: Pixels) -> Vec<Bounds<Pixels>> {
    if count == 0 || area.size.width <= Pixels::ZERO || area.size.height <= Pixels::ZERO {
        return Vec::new();
    }

    let (columns, tile_width) = (1..=count)
        .map(|columns| (columns, tile_width(area, count, columns, gap)))
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .expect("count is at least 1");
    let rows = count.div_ceil(columns);
    let tile = size(
        Pixels::from(tile_width),
        Pixels::from(tile_width / TILE_ASPECT),
    );
    let gap_px = f32::from(gap);
    let grid_height = rows as f32 * f32::from(tile.height) + (rows - 1) as f32 * gap_px;
    let top = f32::from(area.origin.y) + (f32::from(area.size.height) - grid_height) / 2.;

    (0..count)
        .map(|ix| {
            let row = ix / columns;
            let in_row = if row == rows - 1 {
                count - row * columns
            } else {
                columns
            };
            let row_width = in_row as f32 * tile_width + (in_row - 1) as f32 * gap_px;
            let left = f32::from(area.origin.x) + (f32::from(area.size.width) - row_width) / 2.;
            let column = ix % columns;
            Bounds::new(
                point(
                    Pixels::from(left + column as f32 * (tile_width + gap_px)),
                    Pixels::from(top + row as f32 * (f32::from(tile.height) + gap_px)),
                ),
                tile,
            )
        })
        .collect()
}

/// Returns one cell per tile for a portrait stage, such as a phone held upright: one column for up to two tiles,
/// two columns beyond that, and the cells fill the stage instead of keeping 16:9. This is the web client's phone
/// portrait grid (`selectCallLayout`), where a 16:9 tile would be a thin strip.
pub fn portrait(area: Bounds<Pixels>, count: usize, gap: Pixels) -> Vec<Bounds<Pixels>> {
    if count == 0 || area.size.width <= Pixels::ZERO || area.size.height <= Pixels::ZERO {
        return Vec::new();
    }
    let columns = if count <= 2 { 1 } else { 2 };
    let rows = count.div_ceil(columns);
    let gap_px = f32::from(gap);
    let width = (f32::from(area.size.width) - (columns - 1) as f32 * gap_px) / columns as f32;
    let height = (f32::from(area.size.height) - (rows - 1) as f32 * gap_px) / rows as f32;
    (0..count)
        .map(|ix| {
            let (row, column) = (ix / columns, ix % columns);
            // An odd tile out in the last row spans both columns.
            let spans = row == rows - 1 && count % columns == 1 && columns == 2;
            let cell_width = if spans { width * 2. + gap_px } else { width };
            Bounds::new(
                point(
                    area.origin.x + Pixels::from(column as f32 * (width + gap_px)),
                    area.origin.y + Pixels::from(row as f32 * (height + gap_px)),
                ),
                size(Pixels::from(cell_width), Pixels::from(height)),
            )
        })
        .collect()
}

/// Returns one cell per tile, in tile order, with the tile at `main_ix` on stage and everyone else in a strip
/// along the bottom (the web's speaker layout, which pinning a tile selects).
///
/// The stage tile is the largest 16:9 box above the strip. Strip tiles are `strip_height` tall, and shrink when
/// they would not fit side by side.
pub fn speaker(
    area: Bounds<Pixels>,
    count: usize,
    main_ix: usize,
    gap: Pixels,
    strip_height: Pixels,
) -> Vec<Bounds<Pixels>> {
    if count == 0 || main_ix >= count {
        return grid(area, count, gap);
    }
    if count == 1 {
        return grid(area, 1, gap);
    }

    let others = (count - 1) as f32;
    let width = f32::from(area.size.width);
    let gap_px = f32::from(gap);
    let fit_height = (width - (others - 1.) * gap_px) / others / TILE_ASPECT;
    let strip_height = f32::from(strip_height).min(fit_height).max(0.);
    let strip_tile = size(
        Pixels::from(strip_height * TILE_ASPECT),
        Pixels::from(strip_height),
    );
    let strip_width = others * f32::from(strip_tile.width) + (others - 1.) * gap_px;
    let strip_left = f32::from(area.origin.x) + (width - strip_width) / 2.;
    let strip_top = f32::from(area.origin.y) + f32::from(area.size.height) - strip_height;

    let stage = Bounds::new(
        area.origin,
        size(
            area.size.width,
            Pixels::from((strip_top - f32::from(area.origin.y) - gap_px).max(0.)),
        ),
    );
    let main = grid(stage, 1, gap)[0];

    let mut strip_ix = 0.;
    (0..count)
        .map(|ix| {
            if ix == main_ix {
                return main;
            }
            let left = strip_left + strip_ix * (f32::from(strip_tile.width) + gap_px);
            strip_ix += 1.;
            Bounds::new(
                point(Pixels::from(left), Pixels::from(strip_top)),
                strip_tile,
            )
        })
        .collect()
}

/// The widest 16:9 tile that fits `count` tiles in `columns` columns.
fn tile_width(area: Bounds<Pixels>, count: usize, columns: usize, gap: Pixels) -> f32 {
    let rows = count.div_ceil(columns) as f32;
    let columns = columns as f32;
    let gap = f32::from(gap);
    let by_width = (f32::from(area.size.width) - (columns - 1.) * gap) / columns;
    let by_height = (f32::from(area.size.height) - (rows - 1.) * gap) / rows * TILE_ASPECT;
    by_width.min(by_height).max(0.)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::px;

    fn area(width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(0.)), size(px(width), px(height)))
    }

    #[test]
    fn no_tiles_have_no_cells() {
        assert!(grid(area(1280., 720.), 0, px(12.)).is_empty());
    }

    #[test]
    fn one_tile_fills_the_limiting_side() {
        let cells = grid(area(1600., 720.), 1, px(12.));
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].size.height, px(720.));
        assert_eq!(cells[0].size.width, px(1280.));
        // Centered horizontally.
        assert_eq!(cells[0].origin.x, px(160.));
    }

    #[test]
    fn a_wide_stage_puts_two_tiles_side_by_side() {
        let cells = grid(area(1600., 600.), 2, px(12.));
        assert_eq!(cells[0].origin.y, cells[1].origin.y);
        assert!(cells[0].origin.x < cells[1].origin.x);
    }

    #[test]
    fn the_odd_tile_out_is_centered_in_the_last_row() {
        let stage = area(1200., 800.);
        let cells = grid(stage, 3, px(12.));
        let last = cells[2];
        let center = f32::from(last.origin.x) + f32::from(last.size.width) / 2.;
        assert!(
            (center - 600.).abs() < 0.01,
            "last tile centered at {center}"
        );
    }

    #[test]
    fn the_speaker_is_on_stage_above_the_strip() {
        let stage = area(1280., 720.);
        let cells = speaker(stage, 4, 2, px(12.), px(120.));
        let main = cells[2];
        for (ix, cell) in cells.iter().enumerate().filter(|(ix, _)| *ix != 2) {
            assert_eq!(cell.size.height, px(120.), "strip tile {ix}");
            assert!(
                cell.origin.y >= main.bottom_right().y,
                "strip tile {ix} sits below the stage"
            );
            assert!(!cell.intersects(&main));
        }
        assert!(main.size.width > cells[0].size.width * 3.);
    }

    #[test]
    fn a_long_strip_shrinks_to_fit_the_width() {
        let cells = speaker(area(800., 720.), 8, 0, px(12.), px(160.));
        let right = cells[1..]
            .iter()
            .map(|cell| cell.bottom_right().x)
            .fold(px(0.), |a, b| a.max(b));
        assert!(right <= px(800.01));
    }

    #[test]
    fn speaking_alone_is_the_grid() {
        let stage = area(1280., 720.);
        assert_eq!(
            speaker(stage, 1, 0, px(12.), px(120.)),
            grid(stage, 1, px(12.))
        );
    }

    #[test]
    fn a_portrait_stage_fills_with_one_or_two_columns() {
        let stage = area(400., 800.);
        let two = portrait(stage, 2, px(10.));
        assert_eq!(two[0].size.width, px(400.));
        assert_eq!(two[1].origin.y, px(405.));

        let three = portrait(stage, 3, px(10.));
        assert_eq!(three[0].size.width, px(195.));
        assert_eq!(three[1].origin.x, px(205.));
        // The odd tile out spans the full width.
        assert_eq!(three[2].size.width, px(400.));
        assert_eq!(three[2].bottom_right().y, px(800.));
    }

    #[test]
    fn cells_stay_inside_the_area_and_never_overlap() {
        let stage = area(1280., 720.);
        for count in 1..=12 {
            let cells = grid(stage, count, px(12.));
            assert_eq!(cells.len(), count);
            for (ix, cell) in cells.iter().enumerate() {
                assert!(cell.origin.x >= px(-0.01) && cell.origin.y >= px(-0.01));
                assert!(
                    cell.bottom_right().x <= px(1280.01) && cell.bottom_right().y <= px(720.01)
                );
                for other in &cells[ix + 1..] {
                    assert!(
                        !cell.intersects(other),
                        "{count} tiles: {cell:?} overlaps {other:?}"
                    );
                }
            }
        }
    }
}
