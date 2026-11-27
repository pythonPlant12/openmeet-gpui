//! Places participant tiles on the stage, like the web client's grid view (`VideoGrid.vue`).

use gpui_kit::{Bounds, Pixels, point, size};

/// The aspect ratio of a camera tile.
const TILE_ASPECT: f32 = 16. / 9.;

/// Returns one cell per tile, in tile order, for `count` tiles inside `area`.
///
/// It picks the column count that gives the largest 16:9 tiles, then centers the grid in `area`. The last row is
/// centered too, so an odd tile out sits in the middle, as it does on the web.
pub fn layout(area: Bounds<Pixels>, count: usize, gap: Pixels) -> Vec<Bounds<Pixels>> {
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
        assert!(layout(area(1280., 720.), 0, px(12.)).is_empty());
    }

    #[test]
    fn one_tile_fills_the_limiting_side() {
        let cells = layout(area(1600., 720.), 1, px(12.));
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].size.height, px(720.));
        assert_eq!(cells[0].size.width, px(1280.));
        // Centered horizontally.
        assert_eq!(cells[0].origin.x, px(160.));
    }

    #[test]
    fn a_wide_stage_puts_two_tiles_side_by_side() {
        let cells = layout(area(1600., 600.), 2, px(12.));
        assert_eq!(cells[0].origin.y, cells[1].origin.y);
        assert!(cells[0].origin.x < cells[1].origin.x);
    }

    #[test]
    fn the_odd_tile_out_is_centered_in_the_last_row() {
        let stage = area(1200., 800.);
        let cells = layout(stage, 3, px(12.));
        let last = cells[2];
        let center = f32::from(last.origin.x) + f32::from(last.size.width) / 2.;
        assert!(
            (center - 600.).abs() < 0.01,
            "last tile centered at {center}"
        );
    }

    #[test]
    fn cells_stay_inside_the_area_and_never_overlap() {
        let stage = area(1280., 720.);
        for count in 1..=12 {
            let cells = layout(stage, count, px(12.));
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
