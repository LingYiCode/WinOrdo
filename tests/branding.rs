const ICON: &[u8] = include_bytes!("../assets/winordo.ico");
const WINDOW_IMAGE: &[u8] = include_bytes!("../assets/winordo.png");
const SIZES: [usize; 12] = [16, 20, 24, 28, 32, 40, 48, 64, 96, 128, 192, 256];

#[test]
fn windows_icon_contains_every_dpi_size_and_the_same_art_as_the_window() {
    assert_eq!(&ICON[..4], &[0, 0, 1, 0]);
    assert_eq!(u16::from_le_bytes([ICON[4], ICON[5]]) as usize, SIZES.len());
    let mut offset = 6 + SIZES.len() * 16;
    for (entry, size) in ICON[6..offset].as_chunks::<16>().0.iter().zip(SIZES) {
        // A 256 px frame is encoded as zero in the ICO directory.
        assert_eq!(entry[..2], [size as u8; 2]);
        assert_eq!(entry[4..8], [1, 0, 32, 0]);
        assert_eq!(
            u32::from_le_bytes(entry[12..].try_into().unwrap()) as usize,
            offset
        );
        let length = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let png = &ICON[offset..offset + length];
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[12..16], b"IHDR");
        for dimension in png[16..24].as_chunks::<4>().0 {
            assert_eq!(u32::from_be_bytes(*dimension) as usize, size);
        }
        #[cfg(any(windows, target_os = "linux"))]
        {
            let frame = image::load_from_memory_with_format(png, image::ImageFormat::Png)
                .unwrap()
                .into_rgba8();
            let last = size as u32 - 1;
            for (x, y) in [(0, 0), (last, 0), (0, last), (last, last)] {
                assert_eq!(frame.get_pixel(x, y)[3], 0, "{size}px corner ({x}, {y})");
            }
            // The packaged artwork uses alpha 254 at the center.
            let center = size as u32 / 2;
            assert!(frame.get_pixel(center, center)[3] >= 254, "{size}px center");
        }
        if size == 192 {
            assert!(png == WINDOW_IMAGE, "window and shell branding must match");
        }
        offset += length;
    }
    assert_eq!(offset, ICON.len());
}
