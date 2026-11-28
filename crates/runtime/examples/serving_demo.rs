//! Kelson serving reference demo (runnable).
//!
//! Boot: `cargo run -p runtime --features http --example serving_demo -- 8080`
//!
//! Demonstrates, through the real pinned serving plane:
//! - MVC server-side HTML rendering reading config through the generation pin.
//! - A JSON API scoped to the verified principal's tenant.
//! - Kelson MVVC: a client-side action with optimistic-concurrency version check
//!   that patches the view state without a full reload.
//! - Authorization failing closed at the operation boundary.
//! - Live hot-cutover: an admin action publishes a new generation; new requests
//!   see the new banner while the plane keeps serving.
//!
//! Persistence uses an in-memory repository adapter behind an application port.
//! This is the example's dev adapter; production wires the PostgreSQL adapter.

use kernel::identity::{PrincipalId, TenantId};
use runtime::generation::{Generation, ResolvedBehaviour};
use runtime::routing::RadixRouter;
use runtime::serving::http::{spawn, HeaderMap, PrincipalResolver};
use runtime::serving::{
    ServingContext, ServingPlane, ServingRequest, ServingResponse, VerifiedPrincipal,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

// ----- Domain -----

#[derive(Clone, Debug)]
struct Appointment {
    id: String,
    tenant: TenantId,
    patient: String,
    state: String,
    version: u64,
}

// ----- Application port -----

trait AppointmentRepository: Send + Sync {
    fn list(&self, tenant: TenantId) -> Vec<Appointment>;
    fn confirm(&self, tenant: TenantId, id: &str, expected: u64) -> Result<Appointment, String>;
}

// ----- Dev adapter (in-memory) -----

struct InMemoryRepo {
    rows: Mutex<Vec<Appointment>>,
}

impl AppointmentRepository for InMemoryRepo {
    fn list(&self, tenant: TenantId) -> Vec<Appointment> {
        self.rows
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a.tenant == tenant)
            .cloned()
            .collect()
    }

    fn confirm(&self, tenant: TenantId, id: &str, expected: u64) -> Result<Appointment, String> {
        let mut rows = self.rows.lock().unwrap();
        let row = rows
            .iter_mut()
            .find(|a| a.tenant == tenant && a.id == id)
            .ok_or_else(|| "not found in your tenant".to_string())?;
        if row.version != expected {
            return Err(format!(
                "stale version: expected {expected}, current {}",
                row.version
            ));
        }
        if row.state != "Scheduled" {
            return Err(format!("cannot confirm from state {}", row.state));
        }
        row.state = "Confirmed".to_string();
        row.version += 1;
        Ok(row.clone())
    }
}

// ----- Verified principals (demo credential directory) -----

struct DemoDirectory {
    tenant_a: TenantId,
    tenant_b: TenantId,
}

impl PrincipalResolver for DemoDirectory {
    fn resolve(&self, headers: &HeaderMap) -> Option<VerifiedPrincipal> {
        let token = headers
            .get("authorization")?
            .to_str()
            .ok()?
            .strip_prefix("Bearer ")?;
        let (tenant, caps): (TenantId, &[&str]) = match token {
            "clinic-a-token" => (
                self.tenant_a,
                &["appointments.read", "appointments.confirm"],
            ),
            "clinic-b-token" => (
                self.tenant_b,
                &["appointments.read", "appointments.confirm"],
            ),
            "admin-token" => (self.tenant_a, &["admin", "appointments.read"]),
            _ => return None,
        };
        let mut capabilities = BTreeSet::new();
        for c in caps {
            capabilities.insert(c.to_string());
        }
        Some(VerifiedPrincipal {
            tenant_id: tenant,
            principal_id: PrincipalId::new(),
            capabilities,
        })
    }
}

fn behaviour(banner: &str, sequence: u64) -> ResolvedBehaviour {
    let mut router = RadixRouter::new();
    router.get("/", "page.home");
    router.get("/admin", "page.admin");
    router.get("/api/appointments", "api.list");
    router.post("/api/appointments/:id/confirm", "api.confirm");
    router.post("/api/login", "api.login");
    router.post("/admin/cutover", "admin.cutover");
    router.get("/api/slow", "api.slow");
    router.get("/api/whoami", "api.whoami");
    ResolvedBehaviour::new(router)
        .with_config("banner", banner)
        .with_config("generation", sequence.to_string())
        .with_policy("api.list", "appointments.read")
        .with_policy("api.confirm", "appointments.confirm")
        .with_policy("api.whoami", "appointments.read")
        .with_policy("admin.cutover", "admin")
}

const PAGE_JS: &str = r#"
async function api(path, opts, token) {
  const h = Object.assign({'content-type':'application/json'}, opts && opts.headers);
  if (token) h['authorization'] = 'Bearer ' + token;
  const r = await fetch(path, Object.assign({}, opts, {headers:h}));
  return {status:r.status, body:await r.json().catch(()=>null)};
}
function token(){ return localStorage.getItem('kelson_token'); }
async function refresh(){
  const t = token();
  const out = document.getElementById('status');
  if(!t){ out.textContent='Signed out'; document.getElementById('rows').innerHTML=''; return; }
  const r = await api('/api/appointments', {}, t);
  if(r.status!==200){ out.textContent='Error '+r.status; return; }
  out.textContent='Signed in · '+r.body.length+' appointments';
  document.getElementById('rows').innerHTML = r.body.map(a=>
    `<tr id="row-${a.id}"><td>${a.patient}</td><td class="state">${a.state}</td>`+
    `<td class="ver">${a.version}</td><td>`+
    (a.state==='Scheduled'?`<button onclick="confirm('${a.id}',${a.version})">Confirm</button>`:'')+
    `</td></tr>`).join('');
}
async function login(ev){
  ev.preventDefault();
  const user = document.getElementById('user').value;
  const r = await api('/api/login',{method:'POST',body:JSON.stringify({user})});
  if(r.status===200){ localStorage.setItem('kelson_token', r.body.token); await refresh(); }
  else { document.getElementById('status').textContent='Login failed '+r.status; }
}
async function confirm(id, ver){
  const r = await api('/api/appointments/'+id+'/confirm',{method:'POST',body:JSON.stringify({expected_version:ver})}, token());
  const row = document.getElementById('row-'+id);
  if(r.status===200){ row.querySelector('.state').textContent=r.body.state; row.querySelector('.ver').textContent=r.body.version; row.querySelector('button').remove(); }
  else { alert('Confirm rejected: '+(r.body && r.body.error ? r.body.error.message : r.status)); }
}
async function triggerSlow(){
  const out = document.getElementById('deadline');
  out.textContent = 'Waiting on /api/slow (server deadline will cut it off)...';
  const r = await api('/api/slow', {}, token());
  const code = r.body && r.body.error ? r.body.error.code : '';
  out.textContent = 'Deadline result: HTTP ' + r.status + (code ? ' ' + code : '');
}
async function whoami(){
  const out = document.getElementById('whoami');
  const r = await api('/api/whoami', {}, token());
  if(r.status!==200){ out.textContent='Whoami error '+r.status; return; }
  out.textContent = JSON.stringify(r.body);
}
window.addEventListener('DOMContentLoaded', refresh);
"#;

fn home_html(banner: &str, generation: u64) -> String {
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><title>Kelson Clinic</title></head>
<body>
<header><h1 id="banner">{banner}</h1><p id="gen">generation {generation}</p></header>
<section id="auth">
<form onsubmit="login(event)">
<input id="user" placeholder="clinic-a / clinic-b / admin" value="clinic-a">
<button id="login-btn" type="submit">Sign in</button>
</form>
<p id="status">Signed out</p>
</section>
<section id="kernel">
<button id="slow-btn" onclick="triggerSlow()">Trigger deadline (/api/slow)</button>
<button id="whoami-btn" onclick="whoami()">Who am I (/api/whoami)</button>
<p id="deadline">Deadline: idle</p>
<pre id="whoami">context: sign in first</pre>
</section>
<table border="1"><thead><tr><th>Patient</th><th>State</th><th>Version</th><th>Action</th></tr></thead>
<tbody id="rows"></tbody></table>
<script>{PAGE_JS}</script>
</body></html>"#
    )
}

fn register(plane: &Arc<ServingPlane>, repo: Arc<dyn AppointmentRepository>) {
    plane.register("page.home", |_req, lease, _ctx| {
        Box::pin(async move {
            let b = lease.behaviour().unwrap();
            let banner = b.config("banner").unwrap_or("Kelson");
            Ok(ServingResponse::html(home_html(banner, lease.sequence())))
        })
    });

    plane.register("page.admin", |_req, lease, _ctx| {
        Box::pin(async move {
            Ok(ServingResponse::html(format!(
                r#"<!doctype html><html><body><h1 id="banner">Admin · {}</h1>
<button id="cutover" onclick="fetch('/admin/cutover',{{method:'POST',headers:{{'authorization':'Bearer '+localStorage.getItem('kelson_token')}}}}).then(()=>location.reload())">Publish new generation</button>
</body></html>"#,
                lease.behaviour().unwrap().config("banner").unwrap_or("")
            )))
        })
    });

    plane.register("api.login", |req: ServingRequest, _lease, _ctx| {
        Box::pin(async move {
            let user = req.body.get("user").and_then(Value::as_str).unwrap_or("");
            let token = match user {
                "clinic-a" => "clinic-a-token",
                "clinic-b" => "clinic-b-token",
                "admin" => "admin-token",
                _ => return Err(kernel::error::AppError::unauthorized("unknown user")),
            };
            Ok(ServingResponse::json(json!({"token": token, "user": user})))
        })
    });

    let repo_for_list = Arc::clone(&repo);
    plane.register("api.list", move |req: ServingRequest, _lease, _ctx| {
        let repo = Arc::clone(&repo_for_list);
        Box::pin(async move {
            let p = req.principal()?;
            let rows: Vec<Value> = repo
                .list(p.tenant_id)
                .into_iter()
                .map(|a| json!({"id":a.id,"patient":a.patient,"state":a.state,"version":a.version}))
                .collect();
            Ok(ServingResponse::json(Value::Array(rows)))
        })
    });

    let repo_for_confirm = Arc::clone(&repo);
    plane.register("api.confirm", move |req: ServingRequest, _lease, _ctx| {
        let repo = Arc::clone(&repo_for_confirm);
        Box::pin(async move {
            let p = req.principal()?;
            let id = req.param("id").unwrap_or("").to_string();
            let expected = req
                .body
                .get("expected_version")
                .and_then(Value::as_u64)
                .ok_or_else(|| kernel::error::AppError::validation("expected_version required"))?;
            match repo.confirm(p.tenant_id, &id, expected) {
                Ok(a) => Ok(ServingResponse::json(
                    json!({"id":a.id,"state":a.state,"version":a.version}),
                )),
                Err(e) => Err(kernel::error::AppError::conflict(e)),
            }
        })
    });

    // A handler that outlives the plane's request deadline: the serving boundary
    // cuts it off and fails closed with DEADLINE_EXCEEDED (504), observable live.
    plane.register("api.slow", |_req: ServingRequest, lease, _ctx| {
        Box::pin(async move {
            let pinned = lease.sequence();
            tokio::time::sleep(Duration::from_secs(5)).await;
            Ok(ServingResponse::json(
                json!({"pinned_generation": pinned, "slept": true}),
            ))
        })
    });

    // Reads the explicit per-request execution context: verified identity, tenant,
    // pinned generation, capabilities and the live deadline budget.
    plane.register(
        "api.whoami",
        |_req: ServingRequest, _lease, ctx: Arc<ServingContext>| {
            Box::pin(async move {
                let tenant = ctx.tenant()?;
                Ok(ServingResponse::json(json!({
                    "tenant": tenant.as_uuid().to_string(),
                    "principal": ctx.principal_id.map(|p| p.as_uuid().to_string()),
                    "generation": ctx.generation(),
                    "capabilities": ctx.capabilities.iter().collect::<Vec<_>>(),
                    "deadline_remaining_ms": ctx.remaining().as_millis() as u64,
                    "cancelled": ctx.is_cancelled(),
                })))
            })
        },
    );

    // Weak handle avoids a plane<->handler reference cycle.
    let weak = Arc::downgrade(plane);
    plane.register("admin.cutover", move |_req: ServingRequest, lease, _ctx| {
        let weak = weak.clone();
        Box::pin(async move {
            let current = lease.sequence();
            let next = current + 1;
            let banner = format!("Kelson Clinic · hot-cutover gen {next}");
            let gen = Generation::new(next, format!("cutover-{next}"))
                .with_behaviour(behaviour(&banner, next));
            let plane = weak
                .upgrade()
                .ok_or_else(|| kernel::error::AppError::internal("plane gone"))?;
            let published = plane.publish(gen)?;
            Ok(ServingResponse::json(
                json!({"published_generation": published}),
            ))
        })
    });
}

#[tokio::main]
async fn main() {
    let port: u16 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(8080);

    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();
    let dir = Arc::new(DemoDirectory { tenant_a, tenant_b });

    let repo = Arc::new(InMemoryRepo {
        rows: Mutex::new(vec![
            Appointment {
                id: "a1".into(),
                tenant: tenant_a,
                patient: "Alice (Clinic A)".into(),
                state: "Scheduled".into(),
                version: 1,
            },
            Appointment {
                id: "a2".into(),
                tenant: tenant_a,
                patient: "Bob (Clinic A)".into(),
                state: "Scheduled".into(),
                version: 1,
            },
            Appointment {
                id: "b1".into(),
                tenant: tenant_b,
                patient: "Carol (Clinic B)".into(),
                state: "Scheduled".into(),
                version: 1,
            },
        ]),
    });

    let gen1 =
        Generation::new(1, "boot").with_behaviour(behaviour("Kelson Clinic · generation 1", 1));
    // A short request deadline makes the boundary cutoff observable live: /api/slow
    // sleeps 5s and is cut off at 2s with DEADLINE_EXCEEDED (504).
    let plane = Arc::new(ServingPlane::new(gen1).with_request_timeout(Duration::from_secs(2)));
    register(&plane, repo);

    let (addr, _server) = spawn(
        Arc::clone(&plane),
        dir,
        format!("127.0.0.1:{port}").parse().unwrap(),
    )
    .await
    .expect("bind");

    println!("Kelson serving demo listening on http://{addr}");
    println!("users: clinic-a / clinic-b / admin (tenant-scoped)");
    tokio::signal::ctrl_c().await.ok();
}
