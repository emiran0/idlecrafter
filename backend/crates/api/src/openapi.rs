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
    modifiers(&Bearer),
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

/// Pretty JSON with a trailing newline.
pub fn json() -> Result<String, serde_json::Error> {
    ApiDoc::openapi().to_pretty_json().map(|s| s + "\n")
}
