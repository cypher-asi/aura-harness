use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post, put};
use axum::Router;

use crate::handlers;
use crate::state::AppState;

pub fn create_router() -> Router<AppState> {
    Router::new()
        .route("/health", get(handlers::health))
        .route("/v1/messages", post(handlers::proxy::messages))
        .route(
            "/v1/generate-image",
            post(handlers::image_gen::generate_image),
        )
        .route(
            "/v1/generate-image/stream",
            post(handlers::image_gen::generate_image_stream),
        )
        .route(
            "/v1/generate-image/config",
            get(handlers::image_gen::generate_image_config),
        )
        .route("/v1/generate-3d", post(handlers::generate_3d::generate_3d))
        .route(
            "/v1/generate-3d/stream",
            post(handlers::generate_3d::generate_3d_stream),
        )
        .route(
            "/v1/generate-3d/:taskId",
            get(handlers::generate_3d::get_3d_status),
        )
        .route(
            "/v1/generate-video/stream",
            post(handlers::generate_video::generate_video_stream),
        )
        .route(
            "/v1/generate-video/config",
            get(handlers::generate_video::generate_video_config),
        )
        .route("/v1/upload/presign", post(handlers::upload::presign_upload))
        .route("/v1/billing/account", get(handlers::billing::account))
        .route(
            "/v1/billing/subscription",
            get(handlers::billing::subscription),
        )
        .route(
            "/v1/billing/transactions",
            get(handlers::billing::transactions),
        )
        .route("/v1/billing/payments", get(handlers::billing::payments))
        .route(
            "/v1/billing/subscription/checkout",
            post(handlers::billing::actions::checkout),
        )
        .route(
            "/v1/billing/subscription/portal",
            post(handlers::billing::actions::portal),
        )
        .route(
            "/v1/billing/subscription/cancel",
            post(handlers::billing::actions::cancel),
        )
        .route(
            "/v1/attachments/:upload_id/:name",
            put(handlers::attachments::put_attachment)
                .get(handlers::attachments::get_attachment)
                .layer(DefaultBodyLimit::max(handlers::attachments::BODY_LIMIT)),
        )
}
