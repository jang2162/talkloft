use rusqlite_migration::{M, Migrations};

// 순서만 더한다. 이미 배포된 마이그레이션을 고치면 그 판을 이미 돌린 DB와 스키마가 갈라진다.
const MIGRATION_SLICE: &[M<'static>] = &[M::up(include_str!("migrations/0001_init.sql"))];

pub(crate) const MIGRATIONS: Migrations<'static> = Migrations::from_slice(MIGRATION_SLICE);

/// 마이그레이션을 모두 돌린 뒤의 `user_version`.
pub const SCHEMA_VERSION: u32 = MIGRATION_SLICE.len() as u32;
