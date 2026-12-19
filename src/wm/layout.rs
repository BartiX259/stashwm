use crate::wm::config::WMConfig;

use super::ActionButton;
use smithay::utils::{Logical, Point, Rectangle, Size};

pub const PREVIEW_SIZE: (i32, i32) = (300, 200);

pub fn padded(rect: Rectangle<i32, Logical>, pad: i32) -> Rectangle<i32, Logical> {
    padded_custom(rect, pad, pad, pad, pad)
}

pub fn padded_custom(
    rect: Rectangle<i32, Logical>,
    top: i32,
    right: i32,
    bottom: i32,
    left: i32,
) -> Rectangle<i32, Logical> {
    Rectangle::new(
        Point::new(rect.loc.x + left, rect.loc.y + top),
        Size::new(
            (rect.size.w - left - right).max(1),
            (rect.size.h - top - bottom).max(1),
        ),
    )
}

pub fn icon_padding(rect: Rectangle<i32, Logical>) -> i32 {
    let min_dim = rect.size.w.min(rect.size.h);
    if min_dim <= 20 {
        3
    } else if min_dim <= 32 {
        5
    } else {
        min_dim * 27 / 100
    }
}

/// Master on the left, vertical stack on the right
pub fn master_slave_layout(
    screen: Size<i32, Logical>,
    count: usize,
    config: &WMConfig,
) -> Vec<Rectangle<i32, Logical>> {
    if count == 0 {
        return Vec::new();
    }
    let outer_gap = config.outer_gap + config.border_width;
    let mut inner_gap = config.inner_gap;
    inner_gap = if inner_gap == 0 {
        config.border_width
    } else {
        inner_gap + config.border_width * 2
    };
    if count == 1 {
        return vec![padded(Rectangle::from_size(screen), outer_gap)];
    }

    let mut result = Vec::with_capacity(count);

    let usable_w = screen.w - outer_gap * 2 - inner_gap;
    let master_w = ((usable_w as f32) * config.master_ratio).round() as i32;
    let stack_x = outer_gap + inner_gap + master_w;
    let stack_w = screen.w - stack_x - outer_gap;

    // Master (Window 0)
    result.push(Rectangle::new(
        Point::from((outer_gap, outer_gap)),
        Size::from((master_w, screen.h - outer_gap * 2)),
    ));

    // Slaves (Windows 1..N)
    let slave_count = (count - 1) as i32;
    let usable_h = screen.h - outer_gap * 2 - (slave_count - 1) * inner_gap;
    let base_h = usable_h / slave_count;
    let mut remainder = usable_h % slave_count;
    let mut current_y = outer_gap;

    for _ in 0..slave_count {
        let extra = if remainder > 0 { 1 } else { 0 };
        remainder -= extra;
        let h = base_h + extra;
        result.push(Rectangle::new(
            Point::from((stack_x, current_y)),
            Size::from((stack_w, h)),
        ));
        current_y += h + inner_gap;
    }

    result
}

/// Action overlay buttons centered inside a picked-up window
pub fn get_action_buttons(
    window_rect: Rectangle<i32, Logical>,
) -> [(ActionButton, Rectangle<i32, Logical>); 3] {
    let btn_size = Size::from((64, 64));
    let gap = 16;
    let total_w = btn_size.w * 3 + gap * 2;
    let start_x = window_rect.loc.x + (window_rect.size.w - total_w) / 2;
    let btn_y = window_rect.loc.y + (window_rect.size.h - btn_size.h) / 2;

    [
        (
            ActionButton::Minimize,
            Rectangle::new(Point::from((start_x, btn_y)), btn_size),
        ),
        (
            ActionButton::Maximize,
            Rectangle::new(Point::from((start_x + btn_size.w + gap, btn_y)), btn_size),
        ),
        (
            ActionButton::Close,
            Rectangle::new(
                Point::from((start_x + (btn_size.w + gap) * 2, btn_y)),
                btn_size,
            ),
        ),
    ]
}

pub struct StashPreview {
    pub main_rect: Rectangle<i32, Logical>,
    pub preview_rect: Rectangle<i32, Logical>,
    pub close_button: Rectangle<i32, Logical>,
}

pub struct StashLayout {
    pub main_rect: Rectangle<i32, Logical>,
    pub previews: Vec<StashPreview>,
    pub restore_all: Rectangle<i32, Logical>,
    pub close_all: Rectangle<i32, Logical>,
}

impl StashLayout {
    pub fn offset_y(&mut self, dy: i32) {
        self.main_rect.loc.y += dy;
        for p in &mut self.previews {
            p.main_rect.loc.y += dy;
            p.preview_rect.loc.y += dy;
            p.close_button.loc.y += dy;
        }
        self.restore_all.loc.y += dy;
        self.close_all.loc.y += dy;
    }
}

pub fn calculate_stash_layout(screen: Size<i32, Logical>, count: usize) -> StashLayout {
    let pad = 16;
    let gap = 16;
    let size = Size::from(PREVIEW_SIZE);
    let close_size = Size::new(20, 20);

    let max_cols = (((screen.w - 96 + gap) / (size.w + gap)) as usize).max(1);
    let max_rows = (((screen.h - 216 + gap) / (size.h + gap)) as usize).max(1);
    let visible = count.min(max_cols * max_rows);

    let (cols, rows) = if visible <= max_cols {
        (visible, 1)
    } else {
        let r = (visible + max_cols - 1) / max_cols;
        (((visible + r - 1) / r).min(max_cols), r)
    };

    let main_w = if cols > 0 {
        cols as i32 * size.w + (cols as i32 - 1) * gap + pad * 2
    } else {
        200
    };
    let main_h = rows as i32 * size.h + (rows as i32 - 1) * gap + pad * 2;
    let main_loc = Point::new((screen.w - main_w) / 2, screen.h - main_h - 84);
    let main_rect = Rectangle::new(main_loc, Size::new(main_w, main_h));

    let previews = (0..visible)
        .map(|i| {
            let col = i % cols;
            let row = i / cols;
            let in_row = (visible - row * cols).min(cols);
            let x_offset = ((cols - in_row) as i32 * (size.w + gap)) / 2;

            let x = main_loc.x + pad + x_offset + col as i32 * (size.w + gap);
            let y = main_loc.y + pad + row as i32 * (size.h + gap);
            let card = Rectangle::new(Point::new(x, y), size);

            StashPreview {
                main_rect: card,
                preview_rect: padded_custom(card, 30, 8, 8, 8),
                close_button: Rectangle::new(
                    Point::new(x + size.w - close_size.w - 6, y + 6),
                    close_size,
                ),
            }
        })
        .collect();

    let pill_size = Size::new(100, 28);
    let pills_x = (screen.w - (pill_size.w * 2 + 12)) / 2;
    let pills_y = main_rect.loc.y + main_rect.size.h + 10;

    StashLayout {
        main_rect,
        previews,
        restore_all: Rectangle::new(Point::new(pills_x, pills_y), pill_size),
        close_all: Rectangle::new(Point::new(pills_x + pill_size.w + 12, pills_y), pill_size),
    }
}
