//! Connected-component labelling of binary masks.
//!
//! `imageproc` 0.27's `connected_components` sizes its union-find table to
//! the pixel count but numbers components from 1, so it panics
//! (`assertion failed: i < self.count`) when every pixel is foreground,
//! e.g. a 1×1 dark image. [`label_components`] adds a one-pixel background
//! border in that case, which keeps the label count below the pixel count,
//! and crops it off again.

use image::{GenericImageView, GrayImage, ImageBuffer, Luma};
use imageproc::region_labelling::{Connectivity, connected_components};

/// Labels of a mask's 8-connected components: 0 for background (value 0),
/// 1.. for each component, numbered as `imageproc` numbers them.
pub(crate) fn label_components(mask: &GrayImage) -> ImageBuffer<Luma<u32>, Vec<u32>> {
    let background = Luma([0u8]);
    if mask.pixels().any(|p| *p == background) {
        return connected_components(mask, Connectivity::Eight, background);
    }
    let (w, h) = mask.dimensions();
    let mut padded = GrayImage::new(w + 2, h + 2);
    image::imageops::replace(&mut padded, mask, 1, 1);
    let labels = connected_components(&padded, Connectivity::Eight, background);
    labels.view(1, 1, w, h).to_image()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_foreground_pixel_is_one_component() {
        let mask = GrayImage::from_pixel(1, 1, Luma([255]));
        let labels = label_components(&mask);
        assert_eq!(labels.dimensions(), (1, 1));
        assert_eq!(labels.get_pixel(0, 0)[0], 1);
    }

    #[test]
    fn all_foreground_mask_without_background_is_labelled() {
        // Two values that don't connect to each other: every pixel is its
        // own component, the case that overruns imageproc's table.
        let mask = GrayImage::from_fn(3, 1, |x, _| Luma([if x % 2 == 0 { 255 } else { 128 }]));
        let labels = label_components(&mask);
        let mut seen: Vec<u32> = labels.pixels().map(|p| p[0]).collect();
        seen.dedup();
        assert_eq!(seen.len(), 3);
        assert!(seen.iter().all(|&l| l > 0));
    }

    #[test]
    fn masks_with_background_are_labelled_as_before() {
        let mask = GrayImage::from_fn(4, 1, |x, _| Luma([if x == 1 { 0 } else { 255 }]));
        let expected = connected_components(&mask, Connectivity::Eight, Luma([0u8]));
        assert_eq!(label_components(&mask), expected);
    }
}
