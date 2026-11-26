//! 연결 URI 의 QR(D-74 「인증」: `token create` 가 글자와 QR 을 한 번 보인다). 터미널에 유니코드 반칸 블록으로 그린다 —
//! Android 가 화면의 QR 을 찍는다. 그림 파일은 만들지 않는다(토큰이 디스크에 남지 않게).

use qrcode::QrCode;
use qrcode::render::unicode;

pub fn render(text: &str) -> anyhow::Result<String> {
    let code = QrCode::new(text.as_bytes())?;
    Ok(code
        .render::<unicode::Dense1x2>()
        .dark_color(unicode::Dense1x2::Light)
        .light_color(unicode::Dense1x2::Dark)
        .quiet_zone(true)
        .build()
        + "\n")
}
