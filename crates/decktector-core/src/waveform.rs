//! Waveform downsampling shared by every engine.

use crate::model::WaveformSegment;

/// Column count of whole-track preview waveforms (rekordbox convention).
pub const PREVIEW_SEGMENT_COUNT: usize = 400;

/// Display gamma, close enough to sRGB's to average colors by.
const GAMMA: f32 = 2.2;

/// Downsamples a detailed waveform into a fixed-size preview. Each chunk keeps
/// the height of its tallest column, so transients stay visible in the minimap,
/// and the color the whole chunk has on the detail waveform: the tallest column
/// alone is nearly always a kick, and would paint the track in its color.
pub fn build_preview_from_detail(
    detail: &[WaveformSegment],
    segment_count: usize,
) -> Vec<WaveformSegment> {
    if detail.is_empty() {
        return Vec::new();
    }

    let chunk = detail.len() as f64 / segment_count as f64;
    (0..segment_count)
        .map(|i| {
            let start = (i as f64 * chunk).floor() as usize;
            let end = detail
                .len()
                .min((((i + 1) as f64 * chunk).ceil() as usize).max(start + 1));
            let chunk = &detail[start..end];
            WaveformSegment {
                height: chunk.iter().map(|column| column.height).fold(0.0, f32::max),
                color: blend_colors(chunk),
            }
        })
        .collect()
}

/// The color `columns` show as a whole: each weighs as much as the area it
/// covers, and they are averaged as light, which is how the eye blends them.
fn blend_colors(columns: &[WaveformSegment]) -> [u8; 3] {
    let total: f32 = columns.iter().map(|column| column.height).sum();
    if total <= 0.0 {
        return columns.first().map_or([0; 3], |column| column.color);
    }
    std::array::from_fn(|channel| {
        let light: f32 = columns
            .iter()
            .map(|column| column.height * (f32::from(column.color[channel]) / 255.0).powf(GAMMA))
            .sum();
        ((light / total).powf(GAMMA.recip()) * 255.0).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(height: f32) -> WaveformSegment {
        WaveformSegment {
            height,
            color: [0, 0, 0],
        }
    }

    #[test]
    fn empty_detail_yields_empty_preview() {
        assert!(build_preview_from_detail(&[], PREVIEW_SEGMENT_COUNT).is_empty());
    }

    #[test]
    fn keeps_the_tallest_column_of_each_chunk() {
        let detail: Vec<_> = [0.1, 0.9, 0.2, 0.3, 0.8, 0.4].map(segment).into();
        let preview = build_preview_from_detail(&detail, 3);

        assert_eq!(preview.len(), 3);
        assert_eq!(preview[0].height, 0.9);
        assert_eq!(preview[1].height, 0.3);
        assert_eq!(preview[2].height, 0.8);
    }

    #[test]
    fn a_uniform_chunk_keeps_its_exact_color() {
        let column = |height| WaveformSegment {
            height,
            color: [255, 36, 109],
        };
        let preview = build_preview_from_detail(&[column(0.2), column(1.0), column(0.0)], 1);

        assert_eq!(preview[0].color, [255, 36, 109]);
    }

    #[test]
    fn the_color_is_that_of_the_whole_chunk_not_of_its_tallest_column() {
        let kick = WaveformSegment {
            height: 1.0,
            color: [255, 0, 0],
        };
        let hats = WaveformSegment {
            height: 0.5,
            color: [0, 0, 255],
        };
        let preview = build_preview_from_detail(&[kick, hats, hats, hats, hats], 1);

        assert_eq!(preview[0].height, 1.0);
        let [red, green, blue] = preview[0].color;
        assert_eq!(green, 0);
        assert!(blue > red && red > 100, "{red} {blue}");
    }

    #[test]
    fn silence_has_a_color_without_dividing_by_zero() {
        let silence = WaveformSegment {
            height: 0.0,
            color: [0, 0, 36],
        };
        let preview = build_preview_from_detail(&[silence; 4], 2);

        assert_eq!(preview[0], silence);
    }

    #[test]
    fn upsampling_never_reads_out_of_bounds() {
        let detail: Vec<_> = [0.5, 0.6].map(segment).into();
        let preview = build_preview_from_detail(&detail, PREVIEW_SEGMENT_COUNT);

        assert_eq!(preview.len(), PREVIEW_SEGMENT_COUNT);
    }
}
