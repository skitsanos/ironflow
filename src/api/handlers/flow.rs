use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{FromRequest, Request, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};

use crate::engine::WorkflowEngine;
use crate::lua::LuaRuntime;

use super::super::AppState;
use super::super::errors::AppError;
use super::helpers::{decode_base64_source, flow_file_load_error};
use super::types::{RunFlowRequest, RunFlowResponse};

// Inspect the limited, original JSON before serde_json can round a context
// integer and the rounded value becomes part of an idempotency fingerprint.
impl<S: Send + Sync> FromRequest<S> for RunFlowRequest {
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> Result<Self, Response> {
        if !super::helpers::has_json_content_type(request.headers()) {
            return Err(AppError::UnsupportedMediaType(
                "run request body must use an application/json content type".to_string(),
            )
            .into_response());
        }
        let body = Bytes::from_request(request, state)
            .await
            .map_err(IntoResponse::into_response)?;
        crate::util::json_integers::check_run_input(&body)
            .map_err(|message| AppError::BadRequest(message.into()).into_response())?;
        Json::<Self>::from_bytes(&body)
            .map(|Json(request)| request)
            .map_err(IntoResponse::into_response)
    }
}

/// POST /flows/run
#[allow(clippy::expect_used)] // Infallible: source validation guarantees one resolved file.
#[allow(clippy::too_many_lines)] // One request handler: source selection, admission, load and dispatch.
pub async fn run_flow(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: RunFlowRequest,
) -> Result<Json<RunFlowResponse>, AppError> {
    let RunFlowRequest {
        source,
        source_base64,
        file,
        context,
    } = req;
    let source_count = [source.is_some(), source_base64.is_some(), file.is_some()]
        .iter()
        .filter(|&&v| v)
        .count();

    if source_count == 0 {
        return Err(AppError::BadRequest(
            "Exactly one of 'source', 'source_base64', or 'file' is required".to_string(),
        ));
    }
    if source_count > 1 {
        return Err(AppError::BadRequest(
            "Only one of 'source', 'source_base64', or 'file' may be provided".to_string(),
        ));
    }

    let identity = super::super::idempotency::RequestIdentity::from_request(
        &headers,
        source.as_deref(),
        source_base64.as_deref(),
        file.as_deref(),
        context.as_ref(),
    )?;
    if let Some(identity) = &identity {
        match state.store.get_run_info(&identity.run_id).await {
            Ok(existing) => {
                if !identity.matches(&existing.ctx) {
                    return Err(AppError::Conflict(
                        "Idempotency-Key was already used for a different request".to_string(),
                    ));
                }
                return Ok(Json(RunFlowResponse {
                    run_id: existing.id,
                    flow_name: existing.flow_name,
                    status: existing.status.to_string(),
                }));
            }
            Err(error) if error.kind() == crate::storage::StorageErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }

    // Checked only for a run that would be created now: a replay of a request
    // admitted earlier still returns its existing run (IF-181).
    if let Some(context) = &context {
        crate::util::json_depth::check_entries(context)
            .map_err(|error| AppError::BadRequest(format!("context: {error}")))?;
        // Only the scheduler records schedule provenance (IF-203).
        super::reserved_keys::reject_scheduler_context_keys(context, "Request")?;
    }

    reject_inline_source_when_disabled(&state, source.is_some() || source_base64.is_some())?;

    // Run admission covers the whole expensive lifecycle, including Lua flow
    // evaluation. Acquiring after parsing let rejected requests each allocate
    // a separate bounded-but-large VM before receiving 503.
    let run_permit = crate::api::acquire_run_permit(&state.lifecycle, state.metrics.as_deref())?;
    let flow_load_permit = crate::api::acquire_flow_load_permit(state.metrics.as_deref())?;
    let mut resolved_file = None;

    // Parse off the async runtime so a pathological flow cannot pin a worker
    // thread and stall the whole server (IF-038).
    let flow = if let Some(source) = source {
        let registry = state.registry.clone();
        crate::api::supervise_flow_load(
            flow_load_permit,
            async move { LuaRuntime::load_flow_from_string_async(&source, &registry).await },
            state.metrics.clone(),
        )
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed to parse flow: {:#}", e)))?
    } else if let Some(b64) = source_base64 {
        let source = decode_base64_source(&b64)?;
        let registry = state.registry.clone();
        crate::api::supervise_flow_load(
            flow_load_permit,
            async move { LuaRuntime::load_flow_from_string_async(&source, &registry).await },
            state.metrics.clone(),
        )
        .await
        .map_err(|e| AppError::BadRequest(format!("Failed to parse flow: {:#}", e)))?
    } else {
        let file = file.expect("source validation guarantees one file");
        let (path, flow_load_permit) =
            super::resolve_admitted_flow_path(file, state.flows_dir.clone(), flow_load_permit)
                .await?;
        let registry = state.registry.clone();
        let load_path = path.clone();
        let loaded = crate::api::supervise_flow_load(
            flow_load_permit,
            async move { LuaRuntime::load_flow_async(&load_path, &registry).await },
            state.metrics.clone(),
        )
        .await
        .map_err(|e| flow_file_load_error(&path, &e))?;
        resolved_file = Some(path);
        loaded
    };

    // The engine refuses the same flow, but as an internal error: report what
    // `POST /flows/validate` reports, before a run exists (IF-203).
    let errors = super::admission::flow_validation_errors(&flow, &state.registry);
    if !errors.is_empty() {
        return Err(AppError::BadRequest(format!(
            "Flow validation failed: {}",
            errors.join("; ")
        )));
    }

    let mut initial_ctx = context.unwrap_or_default();
    let flow_name = flow.name.clone();

    // Inject _flow_dir for subworkflow path resolution
    if let Some(resolved) = resolved_file {
        if let Some(dir) = std::path::Path::new(&resolved).parent() {
            initial_ctx.insert(
                "_flow_dir".to_string(),
                serde_json::Value::String(dir.to_string_lossy().to_string()),
            );
        }
    } else if let Some(ref flows_dir) = state.flows_dir {
        initial_ctx.insert(
            "_flow_dir".to_string(),
            serde_json::Value::String(flows_dir.to_string_lossy().to_string()),
        );
    }
    if let Some(identity) = &identity {
        identity.insert_marker(&mut initial_ctx);
    }

    let engine = WorkflowEngine::new_with_events(
        state.registry.clone(),
        state.store.clone(),
        state.event_store.clone(),
        state.max_concurrent_tasks,
    )
    .with_metrics(state.metrics.clone());
    let handle = match &identity {
        Some(identity) => match engine
            .start_with_run_id(
                &flow,
                initial_ctx,
                identity.run_id.clone(),
                Some(super::super::idempotency::CONTEXT_KEY),
            )
            .await?
        {
            Some(handle) => handle,
            None => {
                let existing = state.store.get_run_info(&identity.run_id).await?;
                if !identity.matches(&existing.ctx) {
                    return Err(AppError::Conflict(
                        "Idempotency-Key was already used for a different request".to_string(),
                    ));
                }
                return Ok(Json(RunFlowResponse {
                    run_id: existing.id,
                    flow_name: existing.flow_name,
                    status: existing.status.to_string(),
                }));
            }
        },
        None => engine.start(&flow, initial_ctx).await?,
    };
    let run_id = handle.id().to_string();
    crate::api::wait_for_admitted_run(state.lifecycle.clone(), handle, run_permit).await?;

    let run_info = state.store.get_run_info(&run_id).await?;

    Ok(Json(RunFlowResponse {
        run_id,
        flow_name,
        status: run_info.status.to_string(),
    }))
}

/// Inline source evaluates arbitrary caller-controlled Lua. A deployment that
/// exposes only its configured flow catalog must apply this boundary to both
/// execution and validation; file mode remains confined by `flows_dir`.
pub(super) fn reject_inline_source_when_disabled(
    state: &AppState,
    has_inline_source: bool,
) -> Result<(), AppError> {
    if !state.allow_adhoc_flows && has_inline_source {
        return Err(AppError::Forbidden(
            "Inline flow source is disabled on this server (allow_adhoc_flows: false). \
             Use 'file' to access a flow already present in the configured flows directory."
                .to_string(),
        ));
    }

    // Disabling ad-hoc evaluation only creates a fixed catalog when file
    // requests have an explicit root. Without this defense, an API caller
    // could still name any absolute or cwd-existing Lua file readable by the
    // process. Server startup rejects this configuration too; keep the handler
    // check for directly-constructed routers and future embedding callers.
    if !state.allow_adhoc_flows && state.flows_dir.is_none() {
        return Err(AppError::Forbidden(
            "File-based flow access requires a configured flows_dir when ad-hoc flows are disabled"
                .to_string(),
        ));
    }

    Ok(())
}
