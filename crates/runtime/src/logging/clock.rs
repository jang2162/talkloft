use jiff::Zoned;

/// 지금 시각. 파일 날짜·보존 기간·내용 디버그 모드 끝 시각을 모두 이것으로 잰다(시험은 가짜 시계를 넣는다).
pub trait Clock: Send + Sync {
    /// 사용자 시간대의 지금. 파일 이름의 날짜는 이 시간대로 정한다.
    fn now(&self) -> Zoned;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Zoned {
        Zoned::now()
    }
}
