use crate::agents::picture::{Kind, Picture};
use crate::pastes::MOST_BYTES;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use std::io::Cursor;

pub(crate) fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if width == 0
        || height == 0
        || width > 16384
        || height > 16384
        || u64::from(width) * u64::from(height) > 16_777_216
    {
        return None;
    }
    let orientation = decoder.orientation().ok()?;
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    Some(image)
}

pub(crate) fn png(bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut image = decode(bytes)
        .ok_or("The image is invalid or too large.")?
        .into_rgba8();
    for pixel in image.pixels_mut() {
        if pixel[3] == 0 {
            pixel.0 = [0; 4];
        }
    }
    let mut result = Cursor::new(Vec::new());
    image
        .write_to(&mut result, ImageFormat::Png)
        .map_err(|_| "Couldn’t prepare this image.")?;
    Ok(result.into_inner())
}

pub(super) fn edit_source(source: Picture) -> Result<Picture, &'static str> {
    let bytes = png(&source.bytes)?;
    if bytes.len() > MOST_BYTES {
        return Err("The converted image is over 5 MB. Choose a smaller image.");
    }
    Ok(Picture {
        bytes: bytes.into(),
        kind: Kind::Png,
        name: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_edits_drop_the_filename_and_nonvisual_data_but_keep_transparency() {
        let pixels =
            image::RgbaImage::from_raw(3, 1, vec![8, 15, 23, 0, 40, 50, 60, 127, 90, 81, 72, 255])
                .unwrap();
        let mut encoded = Cursor::new(Vec::new());
        pixels.write_to(&mut encoded, ImageFormat::Png).unwrap();
        let mut bytes = encoded.into_inner();
        let marker = b"private-identifier";
        bytes.extend_from_slice(marker);
        let clean = edit_source(Picture {
            bytes: bytes.into(),
            kind: Kind::Png,
            name: Some("confidential.png".into()),
        })
        .unwrap();
        assert_eq!(clean.name, None);
        assert_eq!(clean.kind, Kind::Png);
        assert!(!clean.bytes.windows(marker.len()).any(|s| s == marker));
        let actual = decode(&clean.bytes).unwrap().into_rgba8();
        assert_eq!(actual.get_pixel(0, 0).0, [0; 4]);
        assert_eq!(actual.get_pixel(1, 0), pixels.get_pixel(1, 0));
        assert_eq!(actual.get_pixel(2, 0), pixels.get_pixel(2, 0));
        assert!(png(b"not an image").is_err());
    }
}
