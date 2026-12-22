//! The OpenAPI document (`cargo run -p api -- openapi > openapi/openapi.json`).

use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi};

use crate::core::error::Problem;
use crate::core::gameplay::GameResponse;
use crate::core::session::TokenPair;
use crate::features::{
    account, achievements, auth, chat, combat, content, crafting, equipment, friends, inventory,
    leaderboard, market, player, production, quests, realtime,
};

#[derive(OpenApi)]
#[openapi(
    info(title = "IdleCrafter API", version = "1"),
    paths(
        crate::app::healthz,
        crate::app::readyz,
        auth::handlers::register,
        auth::handlers::login,
        auth::handlers::apple,
        auth::handlers::refresh,
        auth::handlers::logout,
        auth::handlers::logout_all,
        auth::handlers::verify_email,
        auth::handlers::resend_verification,
        auth::handlers::forgot_password,
        auth::handlers::reset_password,
        account::handlers::me,
        account::handlers::change_password,
        account::handlers::delete_account,
        player::handlers::state,
        content::handlers::content,
        content::handlers::asset,
        production::handlers::set_enabled,
        crafting::handlers::craft_equipment,
        crafting::handlers::queue_job,
        crafting::handlers::cancel_job,
        equipment::handlers::equip,
        equipment::handlers::unequip,
        equipment::handlers::upgrade,
        inventory::handlers::sell,
        inventory::handlers::use_item,
        combat::handlers::biomes,
        combat::handlers::fight,
        combat::handlers::get_fight,
        quests::handlers::list,
        quests::handlers::claim,
        achievements::handlers::list,
        leaderboard::handlers::page,
        leaderboard::handlers::me,
        friends::handlers::list,
        friends::handlers::remove,
        friends::handlers::requests,
        friends::handlers::send,
        friends::handlers::accept,
        friends::handlers::decline,
        friends::handlers::cancel,
        market::handlers::browse,
        market::handlers::create,
        market::handlers::cancel,
        market::handlers::buy,
        market::handlers::me,
        market::handlers::history,
        chat::handlers::history,
        chat::handlers::mutes,
        chat::handlers::mute,
        chat::handlers::unmute,
        chat::handlers::report,
        realtime::handlers::ticket,
        realtime::handlers::connect,
    ),
    components(schemas(Problem, TokenPair, GameResponse)),
    modifiers(&Bearer, &ProblemJson, &OperationIds),
)]
pub struct ApiDoc;

struct Bearer;

impl Modify for Bearer {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "bearer",
            SecurityScheme::Http(
                HttpBuilder::new()
                    .scheme(HttpAuthScheme::Bearer)
                    .description(Some("Opaque access token from /v1/auth/login"))
                    .build(),
            ),
        );
    }
}

/// Error bodies are sent as `application/problem+json` (RFC 9457); utoipa declares them as
/// `application/json`. Generated clients pick a decoder by content type, so the spec must match
/// what the server sends. Also fills in missing response descriptions (required by OpenAPI).
struct ProblemJson;

const PROBLEM_REF: &str = "#/components/schemas/Problem";

impl Modify for ProblemJson {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let Ok(mut doc) = serde_json::to_value(&*openapi) else {
            return;
        };
        let responses = doc
            .get_mut("paths")
            .and_then(serde_json::Value::as_object_mut)
            .into_iter()
            .flat_map(|paths| paths.values_mut())
            .filter_map(serde_json::Value::as_object_mut)
            .flat_map(|item| item.values_mut())
            .filter_map(|op| {
                op.get_mut("responses")
                    .and_then(serde_json::Value::as_object_mut)
            })
            .flat_map(|r| r.iter_mut());
        for (status, response) in responses {
            // OpenAPI requires a description on every response.
            if let Some(r) = response.as_object_mut()
                && r.get("description")
                    .and_then(serde_json::Value::as_str)
                    .is_none_or(str::is_empty)
            {
                let text = axum::http::StatusCode::from_bytes(status.as_bytes())
                    .ok()
                    .and_then(|c| c.canonical_reason())
                    .unwrap_or("Response");
                r.insert("description".into(), text.into());
            }
            let Some(content) = response
                .get_mut("content")
                .and_then(serde_json::Value::as_object_mut)
            else {
                continue;
            };
            let is_problem = content
                .get("application/json")
                .and_then(|c| c.pointer("/schema/$ref"))
                .and_then(serde_json::Value::as_str)
                == Some(PROBLEM_REF);
            if is_problem && let Some(c) = content.remove("application/json") {
                content.insert("application/problem+json".into(), c);
            }
        }
        if let Ok(rewritten) = serde_json::from_value(doc) {
            *openapi = rewritten;
        }
    }
}

/// Operation ids come from handler function names, which repeat across features (`list`, `me`,
/// `history`). Generated clients need unique ids, so each becomes `<tag>_<name>`
/// (`market_history`, `auth_login`).
struct OperationIds;

impl Modify for OperationIds {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        for item in openapi.paths.paths.values_mut() {
            for op in [
                &mut item.get,
                &mut item.put,
                &mut item.post,
                &mut item.delete,
                &mut item.patch,
                &mut item.head,
                &mut item.options,
                &mut item.trace,
            ]
            .into_iter()
            .flatten()
            {
                let tag = op.tags.as_ref().and_then(|t| t.first()).cloned();
                if let (Some(tag), Some(id)) = (tag, op.operation_id.as_mut())
                    && !id.starts_with(&format!("{tag}_"))
                {
                    *id = format!("{tag}_{id}");
                }
            }
        }
    }
}

/// Pretty JSON with a trailing newline.
pub fn json() -> Result<String, serde_json::Error> {
    let mut doc = serde_json::to_value(ApiDoc::openapi())?;
    plain_optional_refs(&mut doc);
    serde_json::to_string_pretty(&doc).map(|s| s + "\n")
}

/// utoipa writes an `Option<Struct>` field as `oneOf: [{ $ref, description }, { type: null }]`.
/// swift-openapi-generator skips that shape silently (the field vanishes from the Swift type),
/// so it becomes a plain `$ref` (with the description beside it, valid in OpenAPI 3.1). The
/// field is still left out of `required`, so clients see it as optional; such fields must use
/// `skip_serializing_if = "Option::is_none"`, so the server leaves them out instead of sending
/// `null`.
fn plain_optional_refs(v: &mut serde_json::Value) {
    use serde_json::Value;
    match v {
        Value::Object(map) => {
            let replacement = map.get("oneOf").and_then(Value::as_array).and_then(|alts| {
                let [first, second] = alts.as_slice() else {
                    return None;
                };
                (second.get("type") == Some(&Value::String("null".into()))
                    && first.get("$ref").is_some())
                .then(|| first.clone())
            });
            if let Some(Value::Object(inner)) = replacement {
                map.remove("oneOf");
                for (k, val) in inner {
                    map.entry(k).or_insert(val);
                }
            }
            for child in map.values_mut() {
                plain_optional_refs(child);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(plain_optional_refs),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn errors_are_problem_json() {
        let doc: serde_json::Value = serde_json::from_str(&super::json().unwrap()).unwrap();
        let login = &doc["paths"]["/v1/auth/login"]["post"]["responses"];
        assert_eq!(
            login["401"]["content"]["application/problem+json"]["schema"]["$ref"],
            super::PROBLEM_REF
        );
        assert!(login["401"]["content"].get("application/json").is_none());
        assert_eq!(login["200"]["description"], "OK");
        assert_eq!(
            doc["paths"]["/v1/auth/login"]["post"]["operationId"],
            "auth_login"
        );
        let mut ids = std::collections::BTreeSet::new();
        let mut n = 0;
        for item in doc["paths"].as_object().unwrap().values() {
            for op in item.as_object().unwrap().values() {
                n += 1;
                ids.insert(op["operationId"].as_str().unwrap().to_owned());
            }
        }
        assert_eq!(ids.len(), n, "operation ids are unique");
        assert!(login["200"]["content"].get("application/json").is_some());
        // Query strings are documented as `in: query` (utoipa's `IntoParams` default is path).
        for (route, item) in doc["paths"].as_object().unwrap() {
            for op in item.as_object().unwrap().values() {
                for p in op["parameters"].as_array().into_iter().flatten() {
                    let name = p["name"].as_str().unwrap();
                    if p["in"] == "path" {
                        assert!(
                            route.contains(&format!("{{{name}}}")),
                            "{route}: `{name}` isn't in the path"
                        );
                    }
                }
            }
        }
        // Optional structs are plain refs (swift-openapi-generator drops `oneOf` + null).
        assert_eq!(
            doc["components"]["schemas"]["GameResponse"]["properties"]["battle"]["$ref"],
            "#/components/schemas/BattleView"
        );
        assert!(!super::json().unwrap().contains(
            "\"application/json\": {\n                \"schema\": {\n                  \"$ref\": \"#/components/schemas/Problem\""
        ));
    }
}
