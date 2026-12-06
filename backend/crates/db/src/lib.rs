//! Database access: migrations (`migrations/`), one repository per aggregate, transaction
//! helpers and the outbox.
//!
//! Must not contain game rules; those live in `domain`.
