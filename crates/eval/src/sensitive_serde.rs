//! `Option<Sensitive<String>>` 를 serde 로 읽고 쓴다. core 의 `Sensitive` 는 serde 를 구현하지 않는다 —
//! 직렬화가 곧 내용을 꺼내는 자리라서, 꺼내는 곳을 매니페스트 읽기와 결과 파일 쓰기로 한정한다.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use talkloft_core::Sensitive;

pub(crate) fn serialize<S: Serializer>(
    value: &Option<Sensitive<String>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    value.as_ref().map(Sensitive::expose).serialize(serializer)
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Sensitive<String>>, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.map(Sensitive::new))
}
