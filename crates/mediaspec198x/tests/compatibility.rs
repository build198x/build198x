//! Casts available to users of mediaspec198x 0.1.1.

use mediaspec198x::{ShowThrough, SpriteColour, SpriteLayout};

#[test]
fn published_sprite_values_keep_their_numeric_codes() {
    assert_eq!(SpriteColour::ScreenCells as u8, 0);
    assert_eq!(ShowThrough::Mask as u8, 0);
    assert_eq!(SpriteLayout::SeparateBlocks as u8, 0);
}
