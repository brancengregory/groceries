//! Small mobile-friendly web UI served by the `groceries serve` command.
//!
//! The page talks JSON to the same [`demo_ffi::GroceryApp`] controller used by
//! the desktop and mobile shells, so hosting/joining tickets and live updates
//! from other peers work against the real Loro store and iroh transport.

use std::collections::HashSet;
use std::convert::Infallible;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Form, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use demo_ffi::{GroceryApp, GroceryError, GroceryItemRecord};
use futures_util::stream::{self, Stream};
use qrcode::QrCode;
use qrcode::render::svg;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast;
use uuid::Uuid;

#[derive(Clone)]
struct AppState {
    app: Arc<GroceryApp>,
    events: broadcast::Sender<()>,
    invite: Option<String>,
    passcode: Option<String>,
    sessions: Arc<Mutex<HashSet<String>>>,
}

impl AppState {
    async fn snapshot(&self) -> Result<Value, ApiError> {
        let app = Arc::clone(&self.app);
        let invite = self.invite.clone();
        run_blocking(app, move |app| snapshot(app, invite.as_deref())).await
    }
}

/// Serves the web UI and JSON API on `bind:port` until the process exits.
pub async fn serve(
    bind: String,
    port: u16,
    app: Arc<GroceryApp>,
    events: broadcast::Sender<()>,
    invite: Option<String>,
    passcode: Option<String>,
) -> Result<(), String> {
    let state = AppState {
        app,
        events,
        invite,
        passcode,
        sessions: Arc::new(Mutex::new(HashSet::new())),
    };
    let router = Router::new()
        .route("/", get(index))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/api/state", get(api_state))
        .route("/api/events", get(api_events))
        .route("/api/add", post(api_add))
        .route("/api/toggle", post(api_toggle))
        .route("/api/move", post(api_move))
        .route("/api/remove", post(api_remove))
        .route("/api/host", post(api_host))
        .route("/api/join", post(api_join))
        .route("/api/stop", post(api_stop))
        .route("/api/qr.svg", get(api_qr_svg))
        .route("/favicon.ico", get(favicon_ico))
        .route("/apple-touch-icon.png", get(apple_touch_icon))
        .route("/manifest.webmanifest", get(manifest))
        .route("/sw.js", get(service_worker))
        .route("/static/icons/{file}", get(icon_asset))
        .route("/static/design-system/tokens.css", get(design_tokens_css))
        .route("/static/app.css", get(app_css))
        .route("/static/design-system/fonts/{*file}", get(design_font))
        .layer(middleware::from_fn_with_state(state.clone(), require_auth))
        .with_state(state);

    let address = format!("{bind}:{port}");
    let listener = tokio::net::TcpListener::bind(&address)
        .await
        .map_err(|error| format!("could not bind web UI on {address}: {error}"))?;
    println!("Serving groceries web UI on http://{address}");
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.flush();
    drop(stdout);

    axum::serve(listener, router)
        .await
        .map_err(|error| format!("web server error: {error}"))
}

fn lock_sessions(state: &AppState) -> std::sync::MutexGuard<'_, HashSet<String>> {
    state
        .sessions
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn session_cookie(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|part| {
            let (name, value) = part.trim().split_once('=')?;
            (name.trim() == "groceries_session").then(|| value.trim())
        })
}

fn is_authenticated(state: &AppState, headers: &HeaderMap) -> bool {
    let Some(token) = session_cookie(headers) else {
        return false;
    };
    lock_sessions(state).contains(token)
}

fn session_cookie_header(token: &str) -> String {
    format!("groceries_session={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age=2592000")
}

fn redirect_with_cookie(location: &str, cookie: &str) -> Response {
    let mut response = Redirect::to(location).into_response();
    if let Ok(value) = HeaderValue::from_str(cookie) {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
    response
}

/// Public routes needed before login: the login form itself, the PWA shell
/// assets (manifest, service worker, icons) that browsers fetch outside the
/// login flow, and the static files they reference.
fn is_public_path(path: &str) -> bool {
    matches!(
        path,
        "/login" | "/favicon.ico" | "/apple-touch-icon.png" | "/manifest.webmanifest" | "/sw.js"
    ) || path.starts_with("/static/")
}

async fn require_auth(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if state.passcode.is_none() {
        return next.run(request).await;
    }
    let path = request.uri().path();
    if is_public_path(path) {
        return next.run(request).await;
    }
    if is_authenticated(&state, request.headers()) {
        return next.run(request).await;
    }
    if path.starts_with("/api/") {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "login required" })),
        )
            .into_response();
    }
    login_page(None).into_response()
}

#[derive(Debug, Deserialize)]
struct LoginRequest {
    passcode: String,
}

fn login_accepted(passcode: &str, invite: Option<&str>, submitted: &str) -> bool {
    if submitted == passcode {
        return true;
    }
    let Some(invite) = invite else {
        return false;
    };
    let invite = invite.trim();
    !invite.is_empty() && submitted.trim() == invite
}

async fn login(State(state): State<AppState>, Form(request): Form<LoginRequest>) -> Response {
    let Some(expected) = state.passcode.as_deref() else {
        return Redirect::to("/").into_response();
    };
    if !login_accepted(expected, state.invite.as_deref(), &request.passcode) {
        return (
            StatusCode::UNAUTHORIZED,
            login_page(Some("Incorrect passcode or invite code. Try again.")),
        )
            .into_response();
    }
    let token = Uuid::new_v4().to_string();
    lock_sessions(&state).insert(token.clone());
    redirect_with_cookie("/", &session_cookie_header(&token))
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(token) = session_cookie(&headers) {
        lock_sessions(&state).remove(token);
    }
    redirect_with_cookie(
        "/",
        "groceries_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0",
    )
}

fn login_page(error: Option<&str>) -> Html<String> {
    let error_html = match error {
        Some(message) => format!(
            r#"<div class="error show" role="alert">{}</div>"#,
            escape_html(message)
        ),
        None => String::new(),
    };
    Html(format!(
        r##"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
  <meta name="theme-color" content="#141312">
  <meta name="mobile-web-app-capable" content="yes">
  <meta name="apple-mobile-web-app-capable" content="yes">
  <meta name="apple-mobile-web-app-title" content="groceries">
  <meta name="apple-mobile-web-app-status-bar-style" content="default">
  <title>groceries · sign in</title>
  <link rel="manifest" href="/manifest.webmanifest">
  <link rel="icon" href="/favicon.ico" sizes="any">
  <link rel="icon" href="/static/icons/favicon.svg" type="image/svg+xml">
  <link rel="apple-touch-icon" href="/apple-touch-icon.png">
  <link rel="stylesheet" href="/static/design-system/tokens.css">
  <link rel="stylesheet" href="/static/app.css">
  <script>
    (function () {{
      try {{
        var theme = localStorage.getItem("groceries-theme");
        if (theme === "light" || theme === "dark") {{
          document.documentElement.setAttribute("data-theme", theme);
        }}
      }} catch (error) {{}}
    }})();
  </script>
</head>
<body>
  <main>
    <section class="panel login-panel">
      <header>
        <h1>groceries</h1>
        <p class="subtitle">Enter the passcode or the shared list invite code to open this shared list.</p>
      </header>
      {error_html}
      <form class="login-form" method="post" action="/login">
        <label for="passcode">Passcode or invite code</label>
        <input id="passcode" name="passcode" type="password" autocomplete="current-password" autofocus required>
        <button class="primary" type="submit">Unlock</button>
      </form>
    </section>
  </main>
  <script>
    (function () {{
      if ('serviceWorker' in navigator) {{
        try {{
          navigator.serviceWorker.register('/sw.js', {{ scope: '/' }}).catch(function () {{}});
        }} catch (error) {{}}
      }}
    }})();
  </script>
</body>
</html>
"##
    ))
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn bad(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
        }
    }

    fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: message.into(),
        }
    }
}

impl From<GroceryError> for ApiError {
    fn from(error: GroceryError) -> Self {
        Self::bad(error.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

async fn run_blocking<T, F>(app: Arc<GroceryApp>, operation: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce(&GroceryApp) -> Result<T, GroceryError> + Send + 'static,
{
    tokio::task::spawn_blocking(move || operation(app.as_ref()))
        .await
        .map_err(|error| ApiError::internal(format!("worker task failed: {error}")))?
        .map_err(ApiError::from)
}

fn state_json(items: Vec<GroceryItemRecord>, syncing: bool, invite: Option<&str>) -> Value {
    let items: Vec<Value> = items
        .into_iter()
        .map(|item| {
            json!({
                "id": item.id,
                "name": item.name,
                "checked": item.checked,
                "order": item.order,
            })
        })
        .collect();
    json!({ "items": items, "syncing": syncing, "invite": invite })
}

fn snapshot(app: &GroceryApp, invite: Option<&str>) -> Result<Value, GroceryError> {
    Ok(state_json(app.list_items()?, app.is_syncing(), invite))
}

async fn index() -> Html<&'static str> {
    Html(INDEX_HTML)
}

const DESIGN_TOKENS_CSS: &str = include_str!("../static/design-system/tokens.css");
const APP_CSS: &str = include_str!("../static/app.css");
const MANIFEST: &str = include_str!("../static/manifest.webmanifest");
const SERVICE_WORKER_JS: &str = include_str!("../static/sw.js");
const FAVICON_ICO: &[u8] = include_bytes!("../static/icons/favicon.ico");
const APPLE_TOUCH_ICON: &[u8] = include_bytes!("../static/icons/apple-touch-icon.png");

const ICONS: &[(&str, &[u8], &str)] = &[
    (
        "favicon.svg",
        include_bytes!("../static/icons/favicon.svg"),
        "image/svg+xml; charset=utf-8",
    ),
    (
        "icon-192.png",
        include_bytes!("../static/icons/icon-192.png"),
        "image/png",
    ),
    (
        "icon-512.png",
        include_bytes!("../static/icons/icon-512.png"),
        "image/png",
    ),
    (
        "icon-maskable-192.png",
        include_bytes!("../static/icons/icon-maskable-192.png"),
        "image/png",
    ),
    (
        "icon-maskable-512.png",
        include_bytes!("../static/icons/icon-maskable-512.png"),
        "image/png",
    ),
];

fn icon_entry(file: &str) -> Option<(&'static [u8], &'static str)> {
    ICONS
        .iter()
        .find(|(name, _, _)| *name == file)
        .map(|(_, bytes, content_type)| (*bytes, *content_type))
}

fn asset_response(bytes: &'static [u8], content_type: &'static str) -> Response {
    let mut response = bytes.into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

const FONTS: &[(&str, &[u8])] = &[
    (
        "league-spartan/league-spartan-latin.woff2",
        include_bytes!("../static/design-system/fonts/league-spartan/league-spartan-latin.woff2"),
    ),
    (
        "league-spartan/league-spartan-latin-ext.woff2",
        include_bytes!(
            "../static/design-system/fonts/league-spartan/league-spartan-latin-ext.woff2"
        ),
    ),
    (
        "ibm-plex-sans/ibm-plex-sans-latin.woff2",
        include_bytes!("../static/design-system/fonts/ibm-plex-sans/ibm-plex-sans-latin.woff2"),
    ),
    (
        "ibm-plex-sans/ibm-plex-sans-latin-ext.woff2",
        include_bytes!("../static/design-system/fonts/ibm-plex-sans/ibm-plex-sans-latin-ext.woff2"),
    ),
];

fn css_response(css: &'static str) -> Response {
    let mut response = css.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/css; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

async fn design_tokens_css() -> Response {
    css_response(DESIGN_TOKENS_CSS)
}

async fn app_css() -> Response {
    css_response(APP_CSS)
}

async fn favicon_ico() -> Response {
    asset_response(FAVICON_ICO, "image/x-icon")
}

async fn apple_touch_icon() -> Response {
    asset_response(APPLE_TOUCH_ICON, "image/png")
}

async fn icon_asset(Path(file): Path<String>) -> Response {
    match icon_entry(&file) {
        Some((bytes, content_type)) => asset_response(bytes, content_type),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn manifest() -> Response {
    let mut response = MANIFEST.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/manifest+json; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

async fn service_worker() -> Response {
    let mut response = SERVICE_WORKER_JS.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/javascript; charset=utf-8"),
    );
    // Revalidate so a new service worker rolls out on the next load.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

async fn design_font(Path(file): Path<String>) -> Response {
    match FONTS.iter().find(|(path, _)| *path == file) {
        Some((_, bytes)) => {
            let mut response = (*bytes).into_response();
            let headers = response.headers_mut();
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("font/woff2"));
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=31536000, immutable"),
            );
            response
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn api_state(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let value = state.snapshot().await?;
    Ok(Json(value))
}

fn state_event(value: Value) -> Event {
    Event::default().event("state").data(value.to_string())
}

async fn api_events(
    State(state): State<AppState>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    // Subscribe before taking the initial snapshot so a change that lands while
    // the snapshot is being built is queued for the stream instead of missed.
    let receiver = state.events.subscribe();
    let initial = state.snapshot().await?;
    let app = Arc::clone(&state.app);
    let invite = state.invite.clone();

    let stream = stream::unfold(
        (receiver, Some(initial), app, invite),
        |(mut receiver, pending, app, invite)| async move {
            if let Some(value) = pending {
                return Some((Ok(state_event(value)), (receiver, None, app, invite)));
            }

            loop {
                match receiver.recv().await {
                    Ok(()) | Err(broadcast::error::RecvError::Lagged(_)) => {
                        while receiver.try_recv().is_ok() {}
                    }
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
                let task_app = Arc::clone(&app);
                let task_invite = invite.clone();
                let value = tokio::task::spawn_blocking(move || {
                    snapshot(&task_app, task_invite.as_deref())
                })
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_else(|| json!({ "error": "snapshot unavailable" }));
                return Some((Ok(state_event(value)), (receiver, None, app, invite)));
            }
        },
    );

    Ok(Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    ))
}

#[derive(Debug, Deserialize)]
struct AddRequest {
    name: String,
}

async fn api_add(
    State(state): State<AppState>,
    Json(request): Json<AddRequest>,
) -> Result<Json<Value>, ApiError> {
    let invite = state.invite.clone();
    let value = run_blocking(Arc::clone(&state.app), move |app| {
        app.add_item(request.name)?;
        snapshot(app, invite.as_deref())
    })
    .await?;
    Ok(Json(value))
}

#[derive(Debug, Deserialize)]
struct IdRequest {
    id: String,
}

async fn api_toggle(
    State(state): State<AppState>,
    Json(request): Json<IdRequest>,
) -> Result<Json<Value>, ApiError> {
    let invite = state.invite.clone();
    let value = run_blocking(Arc::clone(&state.app), move |app| {
        app.toggle_checked(request.id)?;
        snapshot(app, invite.as_deref())
    })
    .await?;
    Ok(Json(value))
}

#[derive(Debug, Deserialize)]
struct MoveRequest {
    id: String,
    to_index: u32,
}

async fn api_move(
    State(state): State<AppState>,
    Json(request): Json<MoveRequest>,
) -> Result<Json<Value>, ApiError> {
    let invite = state.invite.clone();
    let value = run_blocking(Arc::clone(&state.app), move |app| {
        app.move_item(request.id, request.to_index)?;
        snapshot(app, invite.as_deref())
    })
    .await?;
    Ok(Json(value))
}

async fn api_remove(
    State(state): State<AppState>,
    Json(request): Json<IdRequest>,
) -> Result<Json<Value>, ApiError> {
    let invite = state.invite.clone();
    let value = run_blocking(Arc::clone(&state.app), move |app| {
        app.remove_item(request.id)?;
        snapshot(app, invite.as_deref())
    })
    .await?;
    Ok(Json(value))
}

async fn api_host(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let ticket = run_blocking(Arc::clone(&state.app), |app| app.start_host()).await?;
    Ok(Json(json!({ "ticket": ticket })))
}

#[derive(Debug, Deserialize)]
struct JoinRequest {
    ticket: String,
}

async fn api_join(
    State(state): State<AppState>,
    Json(request): Json<JoinRequest>,
) -> Result<Json<Value>, ApiError> {
    let invite = state.invite.clone();
    let value = run_blocking(Arc::clone(&state.app), move |app| {
        app.join_session(request.ticket)?;
        snapshot(app, invite.as_deref())
    })
    .await?;
    Ok(Json(value))
}

const MAX_QR_TEXT_BYTES: usize = 1000;
const QR_SIZE_PX: u32 = 240;

#[derive(Debug, Deserialize)]
struct QrQuery {
    text: String,
}

fn render_qr_svg(text: &str) -> Result<String, String> {
    let code = QrCode::new(text.as_bytes())
        .map_err(|error| format!("could not encode QR code: {error}"))?;
    Ok(code
        .render::<svg::Color>()
        .min_dimensions(QR_SIZE_PX, QR_SIZE_PX)
        .quiet_zone(true)
        .dark_color(svg::Color("#000000"))
        .light_color(svg::Color("#ffffff"))
        .build())
}

async fn api_qr_svg(Query(query): Query<QrQuery>) -> Result<Response, ApiError> {
    if query.text.trim().is_empty() {
        return Err(ApiError::bad("QR text must not be empty"));
    }
    if query.text.len() > MAX_QR_TEXT_BYTES {
        return Err(ApiError::bad("QR text is too long"));
    }
    let svg = render_qr_svg(&query.text).map_err(ApiError::bad)?;
    let mut response = svg.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("image/svg+xml; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

async fn api_stop(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let invite = state.invite.clone();
    let value = run_blocking(Arc::clone(&state.app), move |app| {
        app.stop_sync()?;
        snapshot(app, invite.as_deref())
    })
    .await?;
    Ok(Json(value))
}

const INDEX_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
  <meta name="theme-color" content="#141312">
  <meta name="mobile-web-app-capable" content="yes">
  <meta name="apple-mobile-web-app-capable" content="yes">
  <meta name="apple-mobile-web-app-title" content="groceries">
  <meta name="apple-mobile-web-app-status-bar-style" content="default">
  <title>groceries</title>
  <link rel="manifest" href="/manifest.webmanifest">
  <link rel="icon" href="/favicon.ico" sizes="any">
  <link rel="icon" href="/static/icons/favicon.svg" type="image/svg+xml">
  <link rel="apple-touch-icon" href="/apple-touch-icon.png">
  <link rel="stylesheet" href="/static/design-system/tokens.css">
  <link rel="stylesheet" href="/static/app.css">
  <script>
    (function () {
      try {
        var theme = localStorage.getItem("groceries-theme");
        if (theme === "light" || theme === "dark") {
          document.documentElement.setAttribute("data-theme", theme);
        }
      } catch (error) {}
    })();
  </script>
</head>
<body>
  <main>
    <header class="topbar">
      <div>
        <h1>groceries</h1>
        <p class="subtitle">A local-first, peer-to-peer shopping list.</p>
      </div>
      <button id="theme-toggle" class="theme-toggle" type="button" aria-label="Toggle color theme">Theme</button>
    </header>

    <div id="error" class="error" role="alert"></div>

    <section class="panel">
      <form id="add-form" class="row-line">
        <input id="add-input" type="text" placeholder="Add a grocery item…" autocomplete="off" autocapitalize="sentences" enterkeyhint="done">
        <button class="primary" type="submit">Add</button>
      </form>
      <div class="row-line between">
        <h2>Items</h2>
        <span id="counts" class="meta">0 total · 0 checked</span>
      </div>
      <div id="list"></div>
    </section>

    <section class="panel">
      <div class="row-line">
        <h2>Sync</h2>
        <span id="sync-badge" class="badge off">Idle</span>
        <span id="sync-state" class="status push-right"></span>
      </div>
      <div id="invite-box" class="ticket-box invite-box">
        <div class="row-line between">
          <span class="hint">Shared list invite for native apps</span>
          <button id="invite-copy-btn" class="copy-btn" type="button">Copy</button>
        </div>
        <input id="invite-value" type="text" readonly>
        <img id="invite-qr" class="qr" alt="QR code for the shared list invite" width="240" height="240" hidden>
      </div>
      <div class="row-line">
        <button id="host-btn" type="button">Host this list</button>
        <button id="stop-btn" class="danger" type="button" disabled>Stop sync</button>
      </div>
      <div id="ticket-box" class="ticket-box">
        <div class="row-line between">
          <span class="hint">Share this ticket with the other peer</span>
          <button id="copy-btn" class="copy-btn" type="button">Copy</button>
        </div>
        <input id="ticket-value" type="text" readonly>
        <img id="ticket-qr" class="qr" alt="QR code for the host ticket" width="240" height="240" hidden>
      </div>
      <div class="row-line">
        <input id="join-input" type="text" placeholder="Paste a host ticket…" autocomplete="off" autocapitalize="off" spellcheck="false">
        <button id="join-btn" class="primary" type="button">Join</button>
      </div>
      <p class="hint">Host on one device, then paste its ticket on another desktop, CLI, or phone peer. Changes appear here automatically.</p>
    </section>
  </main>

  <script>
    let items = [];
    let syncing = false;
    let ticket = '';
    let invite = '';
    let inFlight = 0;
    let errorTimer = null;
    let renderedListKey = null;
    let renderedIds = new Set();
    let hasRenderedList = false;

    const listEl = document.getElementById('list');
    const errorEl = document.getElementById('error');
    const countsEl = document.getElementById('counts');
    const badgeEl = document.getElementById('sync-badge');
    const syncStateEl = document.getElementById('sync-state');
    const ticketBoxEl = document.getElementById('ticket-box');
    const ticketValueEl = document.getElementById('ticket-value');
    const inviteBoxEl = document.getElementById('invite-box');
    const inviteValueEl = document.getElementById('invite-value');
    const inviteQrEl = document.getElementById('invite-qr');
    const ticketQrEl = document.getElementById('ticket-qr');
    const stopBtnEl = document.getElementById('stop-btn');
    const hostBtnEl = document.getElementById('host-btn');
    const joinBtnEl = document.getElementById('join-btn');
    const addInputEl = document.getElementById('add-input');
    const joinInputEl = document.getElementById('join-input');

    function escapeHtml(value) {
      return String(value)
        .replaceAll('&', '&amp;')
        .replaceAll('<', '&lt;')
        .replaceAll('>', '&gt;')
        .replaceAll('"', '&quot;')
        .replaceAll("'", '&#39;');
    }
    function escapeAttr(value) { return escapeHtml(value); }

    function showError(message) {
      if (errorTimer) {
        clearTimeout(errorTimer);
        errorTimer = null;
      }
      if (!message) {
        errorEl.textContent = '';
        errorEl.classList.remove('show');
        return;
      }
      errorEl.textContent = message;
      errorEl.classList.add('show');
      errorTimer = setTimeout(() => {
        errorEl.classList.remove('show');
        errorEl.textContent = '';
        errorTimer = null;
      }, 6000);
    }

    async function api(path, options) {
      const response = await fetch(path, options);
      let data = null;
      try {
        data = await response.json();
      } catch (_) {
        data = null;
      }
      if (!response.ok) {
        throw new Error((data && data.error) || `Request failed (${response.status})`);
      }
      return data;
    }

    function applyState(data) {
      if (!data) return;
      if (Array.isArray(data.items)) items = data.items;
      if (typeof data.syncing === 'boolean') syncing = data.syncing;
      if ('invite' in data) invite = typeof data.invite === 'string' ? data.invite : '';
      render();
    }

    function renderQr(imgEl, code) {
      const value = code.trim();
      if (!value) {
        imgEl.hidden = true;
        if (imgEl.dataset.code) {
          imgEl.removeAttribute('src');
          delete imgEl.dataset.code;
        }
        return;
      }
      imgEl.hidden = false;
      if (imgEl.dataset.code !== code) {
        imgEl.dataset.code = code;
        imgEl.src = '/api/qr.svg?text=' + encodeURIComponent(code);
      }
    }

    function render() {
      const checked = items.filter((item) => item.checked).length;
      countsEl.textContent = `${items.length} total · ${checked} checked`;
      badgeEl.textContent = syncing ? 'Active' : 'Idle';
      badgeEl.className = 'badge ' + (syncing ? 'on' : 'off');
      syncStateEl.textContent = syncing ? 'Sync session running' : '';
      stopBtnEl.disabled = !syncing;

      inviteBoxEl.classList.toggle('show', Boolean(invite));
      if (invite && inviteValueEl.value !== invite) {
        inviteValueEl.value = invite;
      }
      ticketBoxEl.classList.toggle('show', Boolean(ticket));
      if (ticket && ticketValueEl.value !== ticket) {
        ticketValueEl.value = ticket;
      }
      renderQr(inviteQrEl, invite);
      renderQr(ticketQrEl, ticket);

      const listKey = items
        .map((item) => `${item.id}\u0000${item.name}\u0000${item.checked ? '1' : '0'}`)
        .join('\u0001');
      if (listKey !== renderedListKey) {
        renderedListKey = listKey;
        renderList();
      }
    }

    function renderList() {
      const nextIds = new Set(items.map((item) => item.id));
      if (!items.length) {
        listEl.innerHTML = '<div class="empty">Your list is empty. Add something above.</div>';
        renderedIds = nextIds;
        hasRenderedList = true;
        return;
      }

      listEl.innerHTML = items.map((item, index) => {
        const id = escapeAttr(item.id);
        const checkedClass = item.checked ? ' checked' : '';
        const newClass = hasRenderedList && !renderedIds.has(item.id) ? ' new' : '';
        const checkMark = item.checked ? '✓' : '';
        const upDisabled = index === 0 ? ' disabled' : '';
        const downDisabled = index === items.length - 1 ? ' disabled' : '';
        return `<div class="item${checkedClass}${newClass}">
          <button type="button" class="checkbox" aria-label="Toggle ${escapeAttr(item.name)}" onclick="toggleItem('${id}')">${checkMark}</button>
          <div class="name" onclick="toggleItem('${id}')">${escapeHtml(item.name)}</div>
          <div class="actions">
            <button type="button" class="icon-btn" aria-label="Move up" onclick="moveItem('${id}', ${index - 1})"${upDisabled}>↑</button>
            <button type="button" class="icon-btn" aria-label="Move down" onclick="moveItem('${id}', ${index + 1})"${downDisabled}>↓</button>
            <button type="button" class="icon-btn remove" aria-label="Remove" onclick="removeItem('${id}')">×</button>
          </div>
        </div>`;
      }).join('');
      renderedIds = nextIds;
      hasRenderedList = true;
    }

    async function act(path, body) {
      inFlight += 1;
      hostBtnEl.disabled = true;
      joinBtnEl.disabled = true;
      try {
        const data = await api(path, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: body === undefined ? undefined : JSON.stringify(body),
        });
        if (data && data.ticket) ticket = data.ticket;
        showError('');
        return data;
      } catch (error) {
        showError(error.message);
        return null;
      } finally {
        inFlight -= 1;
        hostBtnEl.disabled = false;
        joinBtnEl.disabled = false;
        render();
      }
    }

    async function refresh() {
      if (inFlight > 0) return;
      try {
        const data = await api('/api/state');
        applyState(data);
      } catch (error) {
        showError(error.message);
      }
    }

    async function toggleItem(id) {
      const data = await act('/api/toggle', { id });
      applyState(data);
    }
    async function removeItem(id) {
      const data = await act('/api/remove', { id });
      applyState(data);
    }
    async function moveItem(id, toIndex) {
      if (toIndex < 0 || toIndex >= items.length) return;
      const data = await act('/api/move', { id, to_index: toIndex });
      applyState(data);
    }
    async function hostList() {
      const data = await act('/api/host');
      if (data && data.ticket) {
        ticket = data.ticket;
        render();
      }
      await refresh();
    }
    async function joinList() {
      const value = joinInputEl.value.trim();
      if (!value) {
        showError('Paste a host ticket first.');
        return;
      }
      const data = await act('/api/join', { ticket: value });
      if (data) {
        ticket = '';
        joinInputEl.value = '';
        applyState(data);
      }
    }
    async function stopSync() {
      const data = await act('/api/stop');
      ticket = '';
      applyState(data);
    }
    async function copyText(value, inputEl, buttonId) {
      if (!value) return;
      try {
        await navigator.clipboard.writeText(value);
      } catch (_) {
        inputEl.focus();
        inputEl.select();
        try { document.execCommand('copy'); } catch (__) {}
      }
      const button = document.getElementById(buttonId);
      button.textContent = 'Copied';
      setTimeout(() => { button.textContent = 'Copy'; }, 1200);
    }
    async function copyTicket() {
      await copyText(ticket, ticketValueEl, 'copy-btn');
    }
    async function copyInvite() {
      await copyText(invite, inviteValueEl, 'invite-copy-btn');
    }

    document.getElementById('add-form').addEventListener('submit', async (event) => {
      event.preventDefault();
      const name = addInputEl.value.trim();
      if (!name) return;
      const data = await act('/api/add', { name });
      if (data) {
        addInputEl.value = '';
        applyState(data);
      }
    });
    document.getElementById('host-btn').addEventListener('click', hostList);
    document.getElementById('join-btn').addEventListener('click', joinList);
    document.getElementById('stop-btn').addEventListener('click', stopSync);
    document.getElementById('copy-btn').addEventListener('click', copyTicket);
    document.getElementById('invite-copy-btn').addEventListener('click', copyInvite);
    joinInputEl.addEventListener('keydown', (event) => {
      if (event.key === 'Enter') {
        event.preventDefault();
        joinList();
      }
    });

    let eventSource = null;
    function connectEvents() {
      if (eventSource) eventSource.close();
      eventSource = new EventSource('/api/events');
      eventSource.addEventListener('state', (event) => {
        try {
          applyState(JSON.parse(event.data));
        } catch (error) {
          showError('Could not parse live update');
        }
      });
    }

    refresh();
    connectEvents();
    setInterval(refresh, 30000);
  </script>
  <script>
    (function () {
      var root = document.documentElement;
      var button = document.getElementById("theme-toggle");
      if (!button) return;

      function currentTheme() {
        var explicit = root.getAttribute("data-theme");
        if (explicit === "light" || explicit === "dark") return explicit;
        return window.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
      }

      function updateMeta() {
        var meta = document.querySelector('meta[name="theme-color"]');
        if (meta) {
          meta.setAttribute("content", currentTheme() === "light" ? "#ebe6dd" : "#141312");
        }
      }

      button.addEventListener("click", function () {
        var next = currentTheme() === "light" ? "dark" : "light";
        root.setAttribute("data-theme", next);
        try {
          localStorage.setItem("groceries-theme", next);
        } catch (error) {}
        updateMeta();
      });

      updateMeta();
    })();
  </script>
  <script>
    (function () {
      if ('serviceWorker' in navigator) {
        try {
          navigator.serviceWorker.register('/sw.js', { scope: '/' }).catch(function () {});
        } catch (error) {}
      }
    })();
  </script>
</body>
</html>
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_cookie_finds_token_among_cookies() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("theme=dark; groceries_session=abc123; other=1"),
        );
        assert_eq!(session_cookie(&headers), Some("abc123"));
    }

    #[test]
    fn session_cookie_missing_returns_none() {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, HeaderValue::from_static("theme=dark"));
        assert_eq!(session_cookie(&headers), None);
    }

    #[test]
    fn login_page_includes_form_and_styles() {
        let page = login_page(Some("bad pass")).0;
        assert!(page.contains("action=\"/login\""));
        assert!(page.contains("name=\"passcode\""));
        assert!(page.contains("Passcode or invite code"));
        assert!(page.contains("/static/app.css"));
        assert!(page.contains("/static/design-system/tokens.css"));
        assert!(page.contains("bad pass"));
    }

    #[test]
    fn login_accepts_passcode_or_invite() {
        let invite = "groceries-invite-v1:{\"list_id\":\"abc\"}";
        assert!(login_accepted("secret", Some(invite), "secret"));
        assert!(login_accepted("secret", Some(invite), invite));
        assert!(login_accepted(
            "secret",
            Some(&format!("  {invite}\n")),
            &format!("\t{invite} ")
        ));
        assert!(login_accepted("secret", None, "secret"));
        assert!(!login_accepted("secret", Some(invite), "wrong"));
        assert!(!login_accepted("secret", None, invite));
        assert!(!login_accepted("secret", Some("  "), ""));
        assert!(!login_accepted("secret", Some(""), ""));
    }

    #[test]
    fn qr_svg_is_self_contained_and_fits_invite() {
        let invite = demo_ffi::create_invite_code(demo_ffi::SharedListProfile {
            list_id: "d2dcc6d7-4a9e-4aed-8ec0-c7e1c3f0a8c5".to_owned(),
            secret: "s".repeat(64),
            anchor_ticket: "t".repeat(260),
        })
        .expect("invite should encode");
        assert!(invite.len() >= 425);
        let svg = render_qr_svg(&invite).expect("invite should fit in a QR code");
        assert!(svg.starts_with("<?xml"));
        assert!(svg.contains("<svg xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg.contains("</svg>"));
        assert!(svg.contains("fill=\"#000000\""));
        assert!(svg.contains("fill=\"#ffffff\""));
        assert!(!svg.contains("href"));
        assert!(!svg.contains("url("));
        assert!(!svg.contains("<script"));
        assert!(!svg.contains("<image"));
    }

    #[tokio::test]
    async fn qr_endpoint_returns_svg() {
        let response = api_qr_svg(Query(QrQuery {
            text: "groceries-invite-v1:{}".to_owned(),
        }))
        .await
        .expect("QR should render");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/svg+xml; charset=utf-8"
        );
        let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let text = String::from_utf8(body.to_vec()).unwrap();
        assert!(text.contains("<svg"));
    }

    #[tokio::test]
    async fn qr_endpoint_rejects_empty_and_oversized_text() {
        for text in [
            String::new(),
            "   ".to_owned(),
            "a".repeat(MAX_QR_TEXT_BYTES + 1),
        ] {
            let Err(error) = api_qr_svg(Query(QrQuery { text })).await else {
                panic!("should reject text");
            };
            assert_eq!(error.status, StatusCode::BAD_REQUEST);
        }
        let edge = "a".repeat(MAX_QR_TEXT_BYTES);
        assert!(api_qr_svg(Query(QrQuery { text: edge })).await.is_ok());
    }

    #[test]
    fn manifest_is_valid_json_with_installable_fields() {
        let manifest: Value =
            serde_json::from_str(MANIFEST).expect("manifest should be valid JSON");
        assert_eq!(manifest["name"], "groceries");
        assert_eq!(manifest["short_name"], "groceries");
        assert_eq!(manifest["id"], "/");
        assert_eq!(manifest["start_url"], "/");
        assert_eq!(manifest["scope"], "/");
        assert_eq!(manifest["display"], "standalone");
        assert_eq!(manifest["background_color"], "#141312");
        assert_eq!(manifest["theme_color"], "#141312");
        assert_eq!(manifest["lang"], "en");
        assert!(
            manifest["description"]
                .as_str()
                .is_some_and(|text| !text.is_empty())
        );

        let icons = manifest["icons"]
            .as_array()
            .expect("icons should be an array");
        for size in ["192x192", "512x512"] {
            for purpose in ["any", "maskable"] {
                let found = icons.iter().any(|icon| {
                    icon["sizes"] == size
                        && icon["type"] == "image/png"
                        && icon["purpose"] == purpose
                        && icon["src"].as_str().is_some_and(|src| {
                            src.strip_prefix("/static/icons/")
                                .and_then(icon_entry)
                                .is_some()
                        })
                });
                assert!(found, "missing {size} {purpose} icon in manifest");
            }
        }
    }

    #[test]
    fn embedded_icons_have_expected_magic_bytes() {
        const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";
        const ICO_MAGIC: &[u8] = b"\x00\x00\x01\x00";
        assert!(FAVICON_ICO.starts_with(ICO_MAGIC));
        assert!(APPLE_TOUCH_ICON.starts_with(PNG_MAGIC));

        for file in [
            "icon-192.png",
            "icon-512.png",
            "icon-maskable-192.png",
            "icon-maskable-512.png",
        ] {
            let (bytes, content_type) = icon_entry(file).expect("icon should be embedded");
            assert!(bytes.starts_with(PNG_MAGIC), "{file} should be a PNG");
            assert_eq!(content_type, "image/png");
        }

        let (svg, content_type) =
            icon_entry("favicon.svg").expect("favicon.svg should be embedded");
        assert!(svg.starts_with(b"<svg"));
        assert_eq!(content_type, "image/svg+xml; charset=utf-8");
    }

    #[tokio::test]
    async fn pwa_assets_return_expected_content_types() {
        let manifest_response = manifest().await;
        assert_eq!(manifest_response.status(), StatusCode::OK);
        assert_eq!(
            manifest_response
                .headers()
                .get(header::CONTENT_TYPE)
                .unwrap(),
            "application/manifest+json; charset=utf-8"
        );
        assert_eq!(
            manifest_response
                .headers()
                .get(header::CACHE_CONTROL)
                .unwrap(),
            "no-cache"
        );

        let sw_response = service_worker().await;
        assert_eq!(sw_response.status(), StatusCode::OK);
        assert_eq!(
            sw_response.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(
            sw_response.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-cache"
        );

        let favicon_response = favicon_ico().await;
        assert_eq!(
            favicon_response
                .headers()
                .get(header::CONTENT_TYPE)
                .unwrap(),
            "image/x-icon"
        );

        let apple_response = apple_touch_icon().await;
        assert_eq!(
            apple_response.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/png"
        );

        let icon_response = icon_asset(Path("icon-512.png".to_owned())).await;
        assert_eq!(icon_response.status(), StatusCode::OK);
        assert_eq!(
            icon_response.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/png"
        );
        let body = axum::body::to_bytes(icon_response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        assert!(body.starts_with(b"\x89PNG\r\n\x1a\n"));

        let missing_response = icon_asset(Path("missing.png".to_owned())).await;
        assert_eq!(missing_response.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn pages_link_manifest_icons_and_register_service_worker() {
        let login = login_page(None).0;
        for page in [INDEX_HTML, login.as_str()] {
            assert!(page.contains("<link rel=\"manifest\" href=\"/manifest.webmanifest\">"));
            assert!(page.contains("<link rel=\"icon\" href=\"/favicon.ico\""));
            assert!(page.contains("href=\"/static/icons/favicon.svg\""));
            assert!(
                page.contains("<link rel=\"apple-touch-icon\" href=\"/apple-touch-icon.png\">")
            );
            assert!(page.contains("name=\"mobile-web-app-capable\""));
            assert!(page.contains("name=\"apple-mobile-web-app-capable\""));
            assert!(page.contains("name=\"apple-mobile-web-app-title\""));
            assert!(page.contains("name=\"apple-mobile-web-app-status-bar-style\""));
            assert!(page.contains("name=\"theme-color\""));
            assert!(page.contains("'serviceWorker' in navigator"));
            assert!(page.contains("navigator.serviceWorker.register('/sw.js'"));
        }
    }

    #[test]
    fn public_paths_exempt_pwa_assets_but_not_app_or_api() {
        for path in [
            "/login",
            "/favicon.ico",
            "/apple-touch-icon.png",
            "/manifest.webmanifest",
            "/sw.js",
            "/static/app.css",
            "/static/icons/favicon.svg",
            "/static/icons/icon-192.png",
            "/static/design-system/tokens.css",
        ] {
            assert!(is_public_path(path), "{path} should be public");
        }
        for path in [
            "/",
            "/api/state",
            "/api/events",
            "/api/qr.svg",
            "/logout",
            "/favicons",
            "/static",
        ] {
            assert!(!is_public_path(path), "{path} should require auth");
        }
    }

    #[test]
    fn service_worker_precaches_shell_and_ignores_api() {
        assert!(SERVICE_WORKER_JS.contains("'/api/'"));
        assert!(SERVICE_WORKER_JS.contains("'/static/app.css'"));
        assert!(SERVICE_WORKER_JS.contains("'/manifest.webmanifest'"));
        assert!(SERVICE_WORKER_JS.contains("/static/icons/icon-maskable-512.png"));
        assert!(SERVICE_WORKER_JS.contains("skipWaiting"));
        assert!(SERVICE_WORKER_JS.contains("clients.claim()"));
    }
}
