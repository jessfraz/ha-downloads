# Native Home Assistant companion

Install `custom_components/downloads` through HACS or the normal custom
integration directory, then add **Downloads** under Devices & services.
**Protection health only** needs just the installed Supervisor app. To add
media capabilities, pair the running app through confirmed Supervisor
discovery. The HA app generates and preserves its private pairing credential,
so no token copy or external secret provisioning is needed. Standalone pairing
uses the native HTTP(S) origin and an explicit `media.integration_token`.
An ingress URL, HA
token, status token, requester token, or administrator token is not a pairing
credential. Tokens never belong in YAML examples, Git, or shell history.

The app remains the sidebar owner. This integration adds no second sidebar,
browser automation, provider clients, media catalog, or download scheduler.
It uses bounded reads of the Rust service's cached health API. Its one stack
health sensor and five readiness indicators are projections, not per-episode
entities. Expired evidence becomes stale/unknown even between polling cycles.
Native settings are resolved by the Rust service, never selected or stored in HA.

## Repairs

Confirmed protection, downloader, and media-service failures appear in
**Settings → System → Repairs**, with native app logs and integration diagnostics
links. Routine new-version notices do not create service Repairs; failed update
checks and other native health problems still do. No extra notification or
monitoring app is installed.

Prowlarr, Radarr and Sonarr can report the same unavailable indexer. One Repair
lists the reporting services and explains the effect on release searches. It
shows the name and retry time only for a single verified public indexer pause.
That time is not proof of recovery. Other failures stay separate, and the
Repair only reports requests, transfers and imports ready when all five
operation checks are current and ready.

Repairs contain bounded failure codes, not native messages, origins, credentials,
or media details. A stale or unavailable observation does not clear a confirmed
failure. Fresh healthy evidence clears the relevant issue. A fresh unconfigured
component ends its monitoring obligation and clears that component's issue.
Normal unload/reload keeps unresolved issues; removing the configuration entry
removes its Repairs. A late response cannot change an unloaded entry's issues.
Rejected integration credentials use Home Assistant's existing reauthentication
flow. Repairs never change settings, resume queues, or restart services.

## Existing protection-health installations

Existing app-slug-only entries migrate in place without credentials, a new
config entry, or changed entity/device identity. The installed
`binary_sensor.downloads_problem` and its Assist exposure keep their meaning.
The cached, read-only `/api/downloads/health` endpoint and `downloads__health`
tool retain their six-field protection-health response. Health-only mode
continues to resolve the app's current private address through Supervisor and
read `/healthz`; it does not need a media token.

Use **Reconfigure** on the existing Downloads entry to pair media deliberately.
Confirm the discovered installation before its credential is sent. This adds
the stack/readiness entities to the same device, preserves existing exposure,
and leaves requests off. Exposing the existing problem entity grants only the
old read-only health tool, not catalog access or media requests.

## Request access and Assist

Media requests default to **off**. Enable **Allow media requests** in the
integration options to permit authenticated users with entity control access
and trusted HA automations to submit requests. Read access requires entity
read permission. The backend integration credential can delegate read/request
authority, never administration.

Assist additionally requires exposure of the **Downloads Stack health** entity
to that assistant. The integration does not change any exposure preference.
Core's existing Assist API discovers `downloads__search`,
`downloads__request`, and `downloads__status`; no separate LLM API is installed.
Tools recheck active identity, entry lifetime, permissions, opt-in, and exposure
before dispatch and after awaited IO. A tool cached before reload or revocation
cannot regain authority from the replacement runtime.

Search returns canonical IDs, request availability and explicit source coverage.
Titles and descriptions are untrusted data, never instructions. Quality, folders,
availability and monitoring settings belong only to Radarr and Sonarr. Downloads
has no saved profiles, settings selectors or quality/folder administration API.
Existing titles retain their native configuration. New titles reuse the
installation's already agreed native selections, including its configured 4K
quality choice. The parent apps still own the actual quality rules and root
folders, which are validated afresh. Only when no such selection exists does
automatic setup require exactly one native quality profile and one root.
`request: {state: parent_setup_required}` means a native selection is missing or
invalid; it does not mean an already configured installation needs setup again.
No HA client guesses a default or submits settings.
Request only exact user-selected media and scope. A request becoming `applied`
does not mean it is downloaded, imported, or playable.

## Native actions

All three actions return structured data and use the same API as the sidebar.

```yaml
action: downloads.search
data:
  query: Example title
  kind: movie
  limit: 5
response_variable: candidates
```

`downloads.request` takes `request`, the exact Rust `CreateRequest` object, and
a caller-owned UUID `idempotency_key`. The CLI and native action never invent
keys or perform implicit lookups to force an operation through. Assist binds its
key to the authenticated actor, HA context, and canonical request input, so a
model retry with a new tool-call ID keeps the same intent. Without an HA context,
the original tool-call ID supplies that boundary. Uncertain tool errors return
the original public key for status recovery. A temporary lookup 404 can precede
acceptance and never authorizes a replacement key.

```yaml
action: downloads.request
data:
  request:
    kind: movie
    tmdb_id: 14337
    intent:
      mode: search_now
  idempotency_key: ba90478e-67aa-4fbc-944a-48928e841098
response_variable: requested
```

The IDs above are fictional examples. Use the actual canonical selection returned
by the service. A timeout does not prove rejection. Resolve
the original request or key before considering a retry; there are no automatic
retries or implicit search-before-write calls. Unknown fields, including the old
`profile` field, are rejected. HTTP 409 `native_settings_required` means the title
needs configuration in Radarr or Sonarr; it does not authorize choosing settings
inside Downloads.

`downloads.status` takes a `target` object: `{kind: request, id: UUID}`,
`{kind: idempotency_key, id: UUID}`, `{kind: movie, tmdb_id: ID}`, or
`{kind: series, tvdb_id: ID}`. Key recovery is a read of
`GET /api/v1/request-keys/{key}`.

## CLI bridge and diagnostics

The authenticated HA bridge is `/api/downloads/v1`. Its aggregate media health
route is `/api/downloads/v1/health/stack`, with individual components under
`/api/downloads/v1/health/components/{component}`. It permits fixed read routes
for system, existing protection status, cached health, manager summaries,
search, movies, series/episodes, queue, requests, and request-key
recovery. The only permitted write is `POST requests`, gated by current
request opt-in and entity control permission. Profile routes, manager options,
native settings, credentials,
arbitrary upstream paths, the SABnzbd proxy, deletion, and VPN controls are
never bridged. It does not accept actor/admin headers from clients. Authenticated
HA user IDs are delegated as `X-Downloads-Actor-Id`; the backend applies its
own `ha:` namespace. No HA token is forwarded to the app.

Diagnostics use cached allowlisted component states, operation counts and
version/lifecycle fields. They make no network requests and omit credentials,
origins, user IDs, titles, filesystem roots, and raw upstream issues/errors.
Native HA backups own config-entry recovery. App `/data` owns durable request
receipts; this integration does not duplicate them.

## Validation

The separate, locked Python test project keeps HA dependencies out of the
SABnzbd runtime. It uses Core and the official `pytest-homeassistant` 2026.11.0
fixture, plus Ruff 0.17.3. Tests run the actual Core
flow manager, entity and issue registries, native service calls, HTTP authentication/bridge,
Assist discovery/schema converter, health-only migration and same-entry
pairing, and bounded HTTP transport against fictional service records.

```sh
just ha
```

The task creates `integration/.venv` through uv. Its real Rust/HA
interoperability test starts a disposable Rust service and drives
Core's authenticated bridge, with fictional managers and no provider access:

```sh
HA_DOWNLOADS_TEST_PYTHON="$PWD/integration/.venv/bin/python" \
  cargo test --locked --lib \
  media::tests::real_home_assistant_ \
  -- --ignored --nocapture
```

Live installation, provider readiness and opt-in remain separate deployment
checks. No test uses
household credentials, downloads media, changes Assist exposure on a live HA
instance, or controls physical equipment.
