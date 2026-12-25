//! 미리보기 패널의 글을 말로 고치는 요청 (D-92). 글자 범위, 목적, 바꿀 자리의 띄어쓰기를 맡는다.
//!
//! 화면(에디터)은 위치를 UTF-16 으로 세고 Rust 는 UTF-8 로 센다. 줄바꿈은 에디터가 보낸 글 그대로(`\n`) 센다 — 다른
//! 사본으로 세면 어긋난다. 지시로 고치는 둘의 LLM 요청과 출력 검사는 [`Cleaner::edit`](crate::Cleaner::edit)이다.

use std::fmt;
use std::ops::Range;

use crate::sensitive::Sensitive;

/// 화면이 보낸 글자 위치(UTF-16 단위, `to` 는 포함하지 않는다).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Utf16Range {
    pub from: u32,
    pub to: u32,
}

impl Utf16Range {
    /// `text` 의 바이트 범위. 글자 중간(서로게이트 쌍의 가운데)이나 글 밖을 가리키거나 앞뒤가 바뀌었으면 `None`.
    pub fn to_bytes(self, text: &str) -> Option<Range<usize>> {
        (self.from <= self.to).then_some(())?;
        Some(byte_at(text, self.from)?..byte_at(text, self.to)?)
    }
}

fn byte_at(text: &str, position: u32) -> Option<usize> {
    let mut units = 0;
    for (byte, c) in text.char_indices() {
        if units >= position {
            return (units == position).then_some(byte);
        }
        units += if c.len_utf16() == 2 { 2 } else { 1 };
    }
    (units == position).then_some(text.len())
}

/// 말로 고치는 목적.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditPurpose {
    /// 전체 내용 수정. 말은 지시다.
    All,
    /// 선택영역 수정. 말은 지시다.
    Selection,
    /// 다시 녹음. 말은 선택한 부분을 대신할 새 내용이다.
    Respeak,
    /// 커서에 추가. 말은 커서 자리에 끼울 새 내용이다.
    Append,
}

impl EditPurpose {
    /// 말이 지시인가. 지시는 어떤 실패에서도 글에 넣지 않는다.
    pub fn is_instruction(self) -> bool {
        matches!(self, Self::All | Self::Selection)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "edit_all",
            Self::Selection => "edit_selection",
            Self::Respeak => "respeak",
            Self::Append => "append",
        }
    }
}

/// 고치기 시작한 순간의 패널 글, 선택, 커서. 위치는 만들 때 확인해 늘 글자 경계다.
#[derive(Clone, PartialEq)]
pub struct EditTarget {
    text: Sensitive<String>,
    selection: Utf16Range,
    head: u32,
    selected: Range<usize>,
    cursor: usize,
}

impl fmt::Debug for EditTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "EditTarget({:?})", self.text)
    }
}

impl EditTarget {
    /// `head` 는 커서다. 선택이나 커서가 글 밖이나 글자 중간을 가리키면 `None`.
    pub fn new(text: Sensitive<String>, selection: Utf16Range, head: u32) -> Option<Self> {
        let selected = selection.to_bytes(text.expose())?;
        let cursor = byte_at(text.expose(), head)?;
        Some(Self {
            text,
            selection,
            head,
            selected,
            cursor,
        })
    }

    pub fn text(&self) -> &Sensitive<String> {
        &self.text
    }

    /// 이 목적으로 바꿀 범위. 선택이 필요한 목적인데 선택이 없으면 `None`.
    pub fn range(&self, purpose: EditPurpose) -> Option<Utf16Range> {
        match purpose {
            EditPurpose::All => Some(Utf16Range {
                from: 0,
                to: self.text.expose().encode_utf16().count().try_into().ok()?,
            }),
            EditPurpose::Selection | EditPurpose::Respeak => {
                (!self.selected.is_empty()).then_some(self.selection)
            }
            EditPurpose::Append => Some(Utf16Range {
                from: self.head,
                to: self.head,
            }),
        }
    }

    /// 이 목적으로 바꿀 자리에 넣을 글. 빈 내용은 빈 글이다.
    ///
    /// 선택을 대신하는 둘은 선택이 이웃과 맞닿은 모양을 지킨다: `content` 의 앞뒤 공백 대신 선택 안의 앞뒤 공백·줄바꿈을
    /// 되살리고 새 공백은 넣지 않는다. 한국어 조사는 앞말에 붙고(「테스트 코드」+「도」), 줄을 통째로 고르면 선택 끝에
    /// 줄바꿈이 있다. 커서에 추가와, 되살릴 낱말이 없는(공백뿐인) 선택은 이웃과 띄운다.
    pub fn spaced(&self, purpose: EditPurpose, content: &str) -> Sensitive<String> {
        let content = content.trim();
        if content.is_empty() {
            return Sensitive::default();
        }
        let [before, replaced, after] = self.split(purpose);
        let kept = replaced.trim();
        let (lead, trail) = match purpose {
            EditPurpose::All => ("", ""),
            EditPurpose::Selection | EditPurpose::Respeak if !kept.is_empty() => {
                let lead = replaced.len() - replaced.trim_start().len();
                (&replaced[..lead], &replaced[lead + kept.len()..])
            }
            _ => {
                let space = |left: Option<char>, right: Option<char>| match (left, right) {
                    (Some(left), Some(right)) if needs_space(left, right) => " ",
                    _ => "",
                };
                (
                    space(before.chars().last(), content.chars().next()),
                    space(content.chars().last(), after.chars().next()),
                )
            }
        };
        Sensitive::new(format!("{lead}{content}{trail}"))
    }

    /// 글을 `[앞, 바꿀 부분, 뒤]` 로 나눈다. 선택이 필요한데 없으면 커서 자리의 빈 부분이다.
    pub(crate) fn split(&self, purpose: EditPurpose) -> [&str; 3] {
        let text = self.text.expose().as_str();
        let range = match purpose {
            EditPurpose::All => 0..text.len(),
            EditPurpose::Selection | EditPurpose::Respeak if !self.selected.is_empty() => {
                self.selected.clone()
            }
            _ => self.cursor..self.cursor,
        };
        [
            &text[..range.start],
            &text[range.clone()],
            &text[range.end..],
        ]
    }

    /// 선택한 바이트 범위(선택이 없으면 `None`)와 커서의 바이트 자리.
    pub(crate) fn marks(&self) -> (Option<Range<usize>>, usize) {
        let selected = (!self.selected.is_empty()).then(|| self.selected.clone());
        (selected, self.cursor)
    }
}

/// 맞닿은 두 글자 사이에 한 칸을 넣을지. 둘 다 글자·숫자거나 앞이 문장 부호일 때고, 뒤가 문장 부호나 닫는 괄호면 아니다.
///
/// [`space_after_selection`](crate::selection::space_after_selection)은 공백이 아닌 글자면 모두 띄우는 규칙이라 쓰지 않는다
/// (「회의」와 「.」 사이가 벌어진다).
fn needs_space(left: char, right: char) -> bool {
    const ENDS: &str = ".,!?;:…";
    const CLOSES: &str = "。，、！？；：)]}\"'”’」』》〉】";
    if right.is_whitespace() || ENDS.contains(right) || CLOSES.contains(right) {
        return false;
    }
    (left.is_alphanumeric() && right.is_alphanumeric()) || ENDS.contains(left)
}

#[cfg(test)]
pub(crate) mod tests;
