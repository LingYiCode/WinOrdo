use super::{Application, Availability, files};
use std::mem::size_of;
use windows::{
    Win32::{
        Graphics::Gdi::*,
        UI::{
            Shell::SHDefExtractIconW,
            WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO},
        },
    },
    core::HSTRING,
};

pub const ICON_SIZE: u32 = 64;

impl Application {
    /// Read only the embedded image in the selected local executable. Never
    /// follow a shortcut's separate icon location (it may be on a share).
    pub fn icon_bgra(&self) -> Option<Vec<u8>> {
        if self.availability != Availability::Present
            || !self.path.to_ascii_lowercase().ends_with(".exe")
            || !files::fixed_path(&self.path)
        {
            return None;
        }
        let mut icon = HICON::default();
        let mut info = ICONINFO::default();
        unsafe {
            SHDefExtractIconW(
                &HSTRING::from(&self.path),
                0,
                0,
                Some(&mut icon),
                None,
                ICON_SIZE,
            )
            .ok()
            .ok()?;
            if icon.is_invalid() {
                return None;
            }
            let loaded = GetIconInfo(icon, &mut info);
            let _ = DestroyIcon(icon);
            loaded.ok()?;
            let pixels = bitmap_pixels(info.hbmColor);
            for bitmap in [info.hbmColor, info.hbmMask] {
                if !bitmap.is_invalid() {
                    let _ = DeleteObject(bitmap.into());
                }
            }
            pixels
        }
    }
}

fn bitmap_pixels(color: HBITMAP) -> Option<Vec<u8>> {
    let side = ICON_SIZE as i32;
    let mut bm = BITMAP::default();
    let bytes = size_of::<BITMAP>() as i32;
    let mut dib = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        if color.is_invalid()
            || GetObjectW(color.into(), bytes, Some((&raw mut bm).cast())) != bytes
            || (bm.bmWidth, bm.bmHeight) != (side, side)
        {
            return None;
        }
        let mut bgra = vec![0u8; (ICON_SIZE * ICON_SIZE * 4) as usize];
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let rows = GetDIBits(
            dc,
            color,
            0,
            ICON_SIZE,
            Some(bgra.as_mut_ptr().cast()),
            &mut dib,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        // Legacy mask-only icons use the standard app glyph instead.
        (rows == side && bgra.as_chunks::<4>().0.iter().any(|p| p[3] != 0)).then_some(bgra)
    }
}
