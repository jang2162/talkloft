//! 링크를 콘솔 화면에 그릴 QR.

use qrcodegen::{QrCode, QrCodeEcc};

/// QR 의 한 변 칸 수와 검은 칸을 1×1 사각형으로 이은 SVG `d` 글자(데스크톱의 `qr_path` 와 같다). 담을 수 없으면 `None`.
pub fn qr_path(text: &str) -> Option<(u32, String)> {
    let qr = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let size = qr.size();
    let mut path = String::new();
    for y in 0..size {
        for x in 0..size {
            if qr.get_module(x, y) {
                path.push_str(&format!("M{x} {y}h1v1h-1z"));
            }
        }
    }
    Some((u32::try_from(size).ok()?, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_path_draws_one_square_per_dark_module() {
        let (size, path) =
            qr_path("talkloft-sync:1?server=https%3A%2F%2Fa&token=t&key=1.AAAA").unwrap();
        assert!(size >= 21 && (size - 17).is_multiple_of(4), "{size}");
        let squares = path.matches('M').count();
        assert!(squares > 0 && squares < (size * size) as usize);
        assert!(path.starts_with("M0 0h1v1h-1z"), "{path:.40}");
        assert_eq!(qr_path(&"x".repeat(4000)), None);
    }
}
