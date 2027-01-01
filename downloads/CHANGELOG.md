# 0.8.5

- Expand library filters when there’s room. Keep the selected status and
  keyboard focus when the screen narrows.

# 0.8.4

- Group indexer warnings in one repair instead of flagging each service. Show
  the affected source and retry time when Prowlarr confirms them, and keep
  unrelated failures separate.

# 0.8.3

- Show a quiet warning when downloads are ready but a service needs attention.
  Keep search in place and open details automatically only for blocking
  problems.

# 0.8.2

- Start with search, browse titles by poster and show progress where work is
  happening. Keep service problems and request controls easy to reach.

# 0.8.1

- Put Downloads navigation and status in one bar in Home Assistant. Keep
  search and media filters together in landscape and make their labels easier
  to read.

# 0.8.0

- See why an import was reported, including quality changes, Plex verification
  and English subtitle availability. New versions replace the previous notice
  for the same movie or episode.
- With Plex configured, Downloads scans the affected movie or episode folder
  after successful imports and upgrades. No separate HA automation is needed.

# 0.7.10

- Verify imports and subtitles when Plex searches only its own IDs. Downloads
  can now find candidates by title, but still checks the external ID and the
  exact imported file before marking anything ready.

# 0.7.9

- Use the shared default palette, honor custom Home Assistant themes, and give
  the first troubled library item a visible details link without changing its
  position.

# 0.7.8

- Restore readable request buttons after a theme change. Hide empty-state text
  when completed imports are present and show transfer progress in place of a
  stale queued receipt.

# 0.7.7

- Keep the current status and count visible in the phone library. Show the full
  filters on demand, and keep confirmed deletion and download faults clear.

# 0.7.6

- Show submitted requests and active deletions as progress, reserve warnings for
  uncertain outcomes, and use red for confirmed failures. Library rows and
  health checks share the same status colors.

# 0.7.0

- Bookmark Search, Library status filters, Activity, and title details through Home Assistant. Typed search text stays out of new links.
- Library filters and title rows share status colors. Deletion requires a review and verifies the manager, storage, and Plex. Removed titles can be requested again without a permanent import exclusion.
- Pending deletion status can be checked without submitting another deletion. The original request receipt remains available after its title leaves Activity.

# 0.5.1

- Support the native Radarr/Sonarr Transmission authentication handshake while
  keeping GET requests read-only and requiring dedicated RPC credentials.

# 0.5.0

- Add optional Transmission torrents inside the existing Gluetun VPN boundary,
  with authenticated local RPC and native Radarr/Sonarr support.
- Stop completed torrents, cap active uploads at 1 KiB/s, and disable router
  forwarding, local discovery and completion scripts by default.
- Include torrent failures in diagnostics and update the URL parser security fix.

# 0.4.8

- Keep the one-click version repair usable when an older app prevents
  the integration from starting.

# 0.4.7

- Show specific version repair failures and allow retrying the version check.

# 0.4.6

- Match the Home Assistant App and Marketplace icons to the sidebar.

# 0.4.5

- Mark Downloads stable in the Home Assistant app store.

# 0.4.4

- Repair app and companion version mismatches from Home Assistant Repairs.

# 0.4.3

- Fix select spacing and let Dependabot track App Kit releases.

# 0.4.2

- Share the app shell and controls with HA App Kit while keeping Home Assistant
  theme changes and app-only network settings intact.

# 0.4.1

- Enforce the same repository checks and release validation as the other apps.
- Publish tested CLI archives for Linux and Apple Silicon alongside the app.

# 0.4.0

- Keep title and download details in a modal over the originating tab, with
  richer native release/file details and restorable URL history.
- Show completed imports from Radarr and Sonarr, including requests started
  directly in those apps. Notify Home Assistant after new imports and report
  Plex and subtitle verification separately.
- Gate Prowlarr availability notices on an actual Home Assistant package update.
- Add read-only queue details and import history to the API and CLI; expose
  import history through native HA actions and Assist.

# 0.3.1

- Report confirmed Downloads and media-service failures in native Home Assistant
  Repairs. Keep unresolved failures through health gaps and clear them after
  fresh recovery.
- Keep routine release notices out of service faults while retaining failed
  update checks.

# 0.3.0

Removes Downloads profile management from the sidebar, API, CLI and Assist.
Existing native quality and library selections stay private and automatic;
Radarr/Sonarr keep ownership of their rules. The sidebar no longer embeds
advanced downloader settings. Existing titles keep native configuration, and
new titles follow native Add defaults for availability and season folders.
Accepted requests survive the journal migration. Health warnings now identify
available upstream updates clearly. The shared header/footer stays unchanged.

# 0.2.0

Search and request movies or exact TV seasons with saved Radarr/Sonarr profiles
in the Downloads sidebar. Add typed media APIs, durable request recovery,
component health, native Assist tools, and CLI media commands. Keep existing
health, status, problem sensor, and CLI contracts compatible.
Pair through Supervisor using a stable private app credential, with no manual
token provisioning. Check Plex identity health without requiring a token.

# 0.1.7

Match SABnzbd's required native decoder version and check its actual native
compatibility flag before reporting readiness. Keep module failures distinct
from VPN outages. Verify packaged module compatibility and image source labels.

# 0.1.6

Expose fresh functional readiness through the existing internal health endpoint
and a native, read-only Home Assistant integration. Track downloader API checks,
retain typed terminal failure details, and reject stale ready snapshots in the
doctor command. Add an exposure- and permission-gated Assist health query.
Align the panel header and footer with the other apps, including its source link.
Add a read-only `ha-downloads` CLI with native and authenticated Home Assistant
transports, typed health/reasons, redacted JSON errors, and honest exit codes.

# 0.1.5

Report terminal service failures as unhealthy so Home Assistant's enabled
watchdog can restart the app. Keep setup and recoverable VPN outages healthy.
Clear current protection checks after services stop, retain their history, and
log the fixed failure reason and final downloader startup probe result.
Honor SABnzbd's Start paused setting instead of forcing the queue paused after
every app restart. Start the downloader only after protection checks pass and
preserve operator pauses during tunnel recovery.

# 0.1.4

Use fresh HTTP connections for local Gluetun probes to avoid reusing connections
near the upstream server's short request deadlines. Keep the same timeouts,
authentication, and protection checks.

# 0.1.3

Distinguish a stopped VPN service from failed health checks and unavailable
status requests. Show per-check results and the most recent failed-check period
in Diagnostic details. Log timestamped check changes, recovery durations and
fixed-message VPN diagnostics without forwarding raw upstream output.

# 0.1.2

Include the dependency updates merged before deployment.

# 0.1.1

Preserve trailing slashes in SABnzbd routes, including setup and login pages.
Request NET_RAW for Gluetun's ping health check in Home Assistant's restricted
runtime. Report handled service failures in the app log.

# 0.1.0

Initial experimental release: a Rust supervisor, Gluetun, SABnzbd, authenticated
Home Assistant ingress, private persistent configuration, and isolated media
storage. Requires deployment validation with the selected VPN provider.
