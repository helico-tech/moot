//! `/<workspace>/mcp` and `/mcp`: every operation of a workspace, and every one of the server, as a tool over Streamable HTTP. With a
//! bearer token, or without one as somebody who is not signed in.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::WWW_AUTHENTICATE;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use moot_api::{AskedHow, ErrorCode, Scope};
use rmcp::model::{
    CacheScope, CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult,
    MetaObject, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager,
};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::Value;

use crate::auth::{self, Address, Asks, Browser};
use crate::http::{Fail, MAX_BODY, all_of, first_part};
use crate::log::{self, within};
use crate::mcp_tools::{self, Block, INSTRUCTIONS};
use crate::ops::{self, Cx, Place};
use crate::{App, Server, VERSION};

#[derive(Clone)]
pub struct Mcp {
    server: Server,
    /// Which of the two addresses this is.
    scope: Scope,
    tools: Arc<ListToolsResult>,
}

fn catalogue(scope: Scope) -> ListToolsResult {
    let list = mcp_tools::catalogue(scope);
    let tools = list.tools.into_iter().map(|tool| {
        let hints = tool.annotations;
        let annotations = ToolAnnotations::new()
            .read_only(hints.read_only_hint)
            .destructive(hints.destructive_hint)
            .idempotent(hints.idempotent_hint)
            .open_world(hints.open_world_hint);
        let mut model = Tool::new(tool.name, tool.description, tool.input_schema).with_annotations(annotations);
        model.meta = tool.meta.map(MetaObject);
        model
    });
    ListToolsResult::with_all_items(tools.collect()).with_ttl_ms(list.ttl_ms).with_cache_scope(CacheScope::Public)
}

pub fn service(server: Server, scope: Scope) -> StreamableHttpService<Mcp, NeverSessionManager> {
    let server = Mcp { server, scope, tools: Arc::new(catalogue(scope)) };
    let config = StreamableHttpServerConfig::default()
        // Every POST stands alone and gets plain JSON, so a restart breaks no client.
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(MAX_BODY)
        // The default is localhost only. It is there against DNS rebinding. Such a page gets here without a token only, and then it
        // hears what anybody hears who asks this server.
        .disable_allowed_hosts();
    StreamableHttpService::new(move || Ok(server.clone()), Arc::new(NeverSessionManager::default()), config)
}

/// Which workspace is asked, by whom, and from where: `admit` puts it on the HTTP request.
#[derive(Clone)]
struct Call {
    /// `None`: it is the server that is asked.
    app: Option<App>,
    asks: Asks,
    address: Address,
    browser: Browser,
    /// For the log. The library answers in a task of its own.
    request: Option<Arc<log::Request>>,
}

/// Lets in who has a token that works, and who has none: then each tool says what it says to nobody. A cookie counts for nothing here.
pub async fn admit(
    State((server, scope)): State<(Server, Scope)>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Result<Response, Fail> {
    let address = auth::address(&server, req.headers(), peer.ip());
    if auth::from_another_site(req.headers()) {
        return Err(auth::another_site(&server, req.headers(), address).into());
    }
    let (head, body) = req.into_parts();
    let mut req = Request::from_parts(head, Body::from(all_of(&server, body).await?));
    let app = (scope == Scope::Workspace).then(|| server.at(first_part(req.uri().path())));
    let route = if app.is_some() { "/{workspace}/mcp" } else { "/mcp" };
    let request = log::Request::new(route, "mcp", app.as_ref().map(|app| app.id));
    let asks = within(request, auth::by_token(&server, app.as_ref(), req.headers())).await?;
    let mut browser = Browser::of(&server, req.headers());
    browser.how = AskedHow::Mcp;
    // One that has ended can still fetch what somebody allowed it. To all else it is nobody.
    let waits = || browser.bearer.is_some_and(|token| server.questions.waits_for(&token, server.clock.now()));
    if asks.account.is_none() && asks.caller.is_none() && auth::has_token(req.headers()) && !waits() {
        let e = auth::wrong_key(&server, "token", address, auth::sign_in_first());
        let is_too_many = e.code == ErrorCode::RateLimited;
        let refused = Fail::from(auth::with_way_in(e, &server, req.headers(), req.uri().path()));
        return Ok(match is_too_many {
            true => refused.into_response(),
            false => ([(WWW_AUTHENTICATE, "Bearer")], refused).into_response(),
        });
    }
    req.extensions_mut().insert(Call { app, asks, address, browser, request: log::now() });
    Ok(next.run(req).await)
}

fn result(answer: mcp_tools::Answer) -> CallToolResult {
    let content = answer
        .content
        .into_iter()
        .map(|block| match block {
            Block::Text { text } => ContentBlock::text(text),
            Block::Image { data, mime_type } => ContentBlock::image(data, mime_type),
        })
        .collect();
    let mut result = if answer.is_error { CallToolResult::error(content) } else { CallToolResult::success(content) };
    result.structured_content = answer.structured_content;
    result
}

impl ServerHandler for Mcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("moot", VERSION))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(self.tools.as_ref().clone())
    }

    async fn call_tool(
        &self,
        req: CallToolRequestParams,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let row = mcp_tools::resolve(self.scope, &req.name).map_err(|e| ErrorData::invalid_params(e.message, None))?;
        let parts = ctx.extensions.get::<http::request::Parts>();
        let call = parts.and_then(|parts| Some((parts, parts.extensions.get::<Call>()?.clone())));
        let (parts, Call { app, asks, address, browser, request }) =
            call.ok_or_else(|| ErrorData::internal_error("Nobody asks.", None))?;
        let cx = Cx { asks, address, browser };
        let place = match (row.scope, &app) {
            (Scope::Workspace, Some(app)) => Place::Workspace(app.clone()),
            _ => Place::Server(self.server.clone()),
        };
        let input = Value::Object(req.arguments.unwrap_or_default());
        let work = async {
            let answer = ops::call(&place, &cx, row, Ok(input)).await;
            if row.scope == Scope::Server {
                // `ops::call` knows of no workspace then, and the token that was used is in one.
                auth::touch(&self.server, app.as_ref(), &cx).await;
            }
            let answer =
                answer.map_err(|e| ops::answered(auth::with_way_in(e, &self.server, &parts.headers, parts.uri.path())));
            result(mcp_tools::answer(row, answer))
        };
        Ok(log::again(request, work).await.into())
    }
}
