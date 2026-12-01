//! File type order of the native Save dialog filters, whose indices are 1-based.
use crate::backend::Format;

pub fn selected_format(index: u32) -> Format {
    match index {
        1 => Format::Jpeg,
        2 => Format::Png,
        4 => Format::Jxl,
        _ => Format::Webp,
    }
}

pub fn format_index(format: Format) -> u32 {
    match format {
        Format::Jpeg => 1,
        Format::Png => 2,
        Format::Webp => 3,
        Format::Jxl => 4,
        // The native dialog lists only the four formats above; PNG keeps every pixel.
        _ => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_filter_indices_round_trip() {
        for format in [Format::Jpeg, Format::Png, Format::Webp, Format::Jxl] {
            assert_eq!(selected_format(format_index(format)), format);
        }
    }
}
