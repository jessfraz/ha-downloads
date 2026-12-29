"""Entry-owned cached projections of the backend's health decisions."""

import logging
from collections.abc import Callable
from contextlib import suppress
from datetime import timedelta

from aiohttp import ClientError
from homeassistant.config_entries import ConfigEntry
from homeassistant.core import HomeAssistant, callback
from homeassistant.exceptions import ConfigEntryAuthFailed
from homeassistant.helpers.event import async_call_later
from homeassistant.helpers.update_coordinator import DataUpdateCoordinator, UpdateFailed
from homeassistant.util import dt as dt_util

from ._app_kit.repairs import VersionRepairs
from ._app_kit.versions import ReleaseVersion
from .client import Actor, DownloadsClient, ResponseTooLarge
from .const import API_PREFIX, DOMAIN
from .imports import ImportNotifications
from .models import HealthSnapshot, System
from .native_health import NativeHealthCoordinator
from .repairs import async_clear, async_report, async_update_components

_LOGGER = logging.getLogger(__name__)


def now_ms() -> int:
    return int(dt_util.utcnow().timestamp() * 1000)


class DownloadsCoordinator(DataUpdateCoordinator[HealthSnapshot]):
    """Do not reproduce dependency logic or probe providers inside HA."""

    def __init__(
        self,
        hass: HomeAssistant,
        entry: ConfigEntry,
        client: DownloadsClient,
        native_health: NativeHealthCoordinator | None = None,
    ) -> None:
        super().__init__(
            hass,
            _LOGGER,
            name=DOMAIN,
            config_entry=entry,
            update_interval=timedelta(seconds=15),
            always_update=False,
        )
        self.client = client
        self.entry = entry
        self.native_health = native_health
        self.system: System | None = None
        self.version_repairs: VersionRepairs | None = None
        self.import_notifications: ImportNotifications | None = None
        self._cancel_expiry: Callable[[], None] | None = None
        entry.async_on_unload(self.async_cancel_expiry)

    @callback
    def async_cancel_expiry(self) -> None:
        """The shared HTTP session is Core-owned; only this timer is ours."""
        if self._cancel_expiry is not None:
            self._cancel_expiry()
            self._cancel_expiry = None

    async def async_shutdown(self) -> None:
        """A stopped owner cannot reconcile late reads or expire cached Repairs."""
        self.async_cancel_expiry()
        await super().async_shutdown()

    @callback
    def async_reconcile_repairs(self) -> None:
        """The entry is a health consumer even when its entities are disabled."""
        if not self._shutdown_requested and self.last_update_success and self.data is not None:
            async_update_components(self.hass, self.entry, self.data, now_ms())

    @callback
    def _schedule_expiry(self, data: HealthSnapshot) -> None:
        self.async_cancel_expiry()
        now = now_ms()
        expiries = [item.expires_at for item in data.readiness]
        expiries.extend(item.expires_at for item in data.components if item.expires_at is not None)
        expiries.extend(
            int(issue.indexer_backoff.disabled_until.timestamp() * 1000)
            for component in data.components
            for issue in component.issues
            if issue.indexer_backoff is not None
        )
        future = [expiry for expiry in expiries if expiry > now]
        if future:
            self._cancel_expiry = async_call_later(
                self.hass, (min(future) - now) / 1000, self._expired
            )

    @callback
    def _expired(self, _now: object) -> None:
        """Invalidate cached entity values exactly when their evidence expires."""
        self._cancel_expiry = None
        if not self._shutdown_requested and self.data is not None:
            self.async_update_listeners()
            self._schedule_expiry(self.data)

    async def async_read_system(self) -> System:
        response = await self.client.request("GET", f"{API_PREFIX}/system")
        if response.status in {401, 403}:
            raise ConfigEntryAuthFailed("The Downloads credential was rejected")
        if response.status != 200:
            raise UpdateFailed("Cannot read Downloads capabilities")
        system = System.parse(response.json())
        if system.role != "integration" or not system.read or system.admin:
            raise ConfigEntryAuthFailed("A dedicated Downloads integration token is required")
        return system

    async def _async_update_data(self) -> HealthSnapshot:
        try:
            system = await self.async_read_system()
            response = await self.client.request(
                "GET", f"{API_PREFIX}/health/stack", actor=Actor("integration")
            )
            if response.status in {401, 403}:
                raise ConfigEntryAuthFailed("The Downloads credential was rejected")
            if response.status != 200:
                raise UpdateFailed("Cannot read Downloads health")
            data = HealthSnapshot.parse(response.json())
        except ConfigEntryAuthFailed:
            # Core owns the credential reauth flow and its native Repair.
            if not self._shutdown_requested:
                async_clear(self.hass, self.entry, "media_connection")
            raise
        except UpdateFailed, ClientError, TimeoutError, ResponseTooLarge, ValueError:
            if not self._shutdown_requested:
                async_report(
                    self.hass,
                    self.entry,
                    "media_connection",
                    "Downloads media health",
                    ("health_unavailable",),
                    unknown=True,
                )
            raise UpdateFailed("Cannot read Downloads health") from None
        # Core stops scheduling on unload but does not cancel an in-flight read.
        # Its former owner must not change Repairs or recreate the expiry timer.
        if not self._shutdown_requested:
            self.system = system
            self._schedule_expiry(data)
            if self.version_repairs is not None:
                with suppress(ValueError):
                    self.version_repairs.async_report(ReleaseVersion.parse(system.version))
        return data
