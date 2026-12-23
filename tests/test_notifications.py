import contextlib
import copy
from datetime import datetime, timedelta, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
import os
from pathlib import Path
import tempfile
import threading
import time
import unittest
from concurrent.futures import ThreadPoolExecutor
from unittest.mock import patch

from quotacore import __main__ as cli
from quotacore import notification_delivery as delivery
from quotacore.notifications import KINDS, STATE_FILE, decide, pending_events, record_refresh

NOW = datetime(2026, 12, 2, 12, tzinfo=timezone.utc)


def settings(**overrides):
    return {"notifications": dict.fromkeys(KINDS, True) | {"enabled": True} | overrides}


def snapshot(now, used, *, reset=None, length=300, provider=None, **window):
    end = reset or NOW + timedelta(hours=5)
    row = {"id": "five_hour", "label": "5 hour", "used_percent": used,
           "window_minutes": length, "resets_at": end.isoformat(), **window}
    record = {"id": "claude", "label": "Account Name <private@example.test>",
              "state": "OK", "captured_at": now.isoformat(), "windows": [row], **(provider or {})}
    return {"generated_at": now.isoformat(), "providers": [record]}


class DecisionTests(unittest.TestCase):
    def test_account_switch_starts_a_new_threshold_baseline(self):
        a = {"account": {"name": "Fictional Alice"}}
        b = {"account": {"name": "Fictional Bob"}}
        _, state = decide({}, snapshot(NOW, 67, provider=a), settings(), NOW)
        later = NOW + timedelta(seconds=1)
        events, switched = decide(state, snapshot(later, 72, provider=b), settings(), later)
        self.assertEqual(events, [])
        self.assertEqual(len(switched), 2)
        self.assertNotIn("Fictional", json.dumps(switched))

    def test_threshold_survives_wall_clock_moving_backwards(self):
        _, state = decide({}, snapshot(NOW, 62), settings(), NOW)
        now = NOW - timedelta(hours=1)
        events, state = decide(state, snapshot(now, 73), settings(), now)
        self.assertEqual([event["level"] for event in events], [70])
        later = now + timedelta(minutes=5)
        self.assertEqual(decide(state, snapshot(later, 74), settings(), later)[0], [])

    def test_reset_alert_survives_first_post_reset_reading_without_deadline(self):
        end = NOW + timedelta(minutes=5)
        _, state = decide({}, snapshot(NOW, 80, reset=end), settings(), NOW)
        for minutes in (1, 2):
            now = end + timedelta(minutes=minutes)
            events, state = decide(state, snapshot(now, 2, resets_at=None), settings(), now)
            self.assertEqual(events, [])
        now = end + timedelta(minutes=3)
        current = snapshot(now, 3, reset=end + timedelta(hours=5))
        events, state = decide(state, current, settings(), now)
        self.assertEqual([event["kind"] for event in events], ["reset"])
        self.assertEqual(decide(state, current, settings(), now)[0], [])

    def test_upward_thresholds_dedup_and_rearm_after_usage_falls(self):
        state = {}
        for seconds, used, expected in ((0, 69, []), (1, 90, [70, 90]), (2, 90, []),
                                         (3, 70, []), (4, 69, []), (5, 95, [70, 90]), (6, 100, [100])):
            now = NOW + timedelta(seconds=seconds)
            before = copy.deepcopy(state)
            events, updated = decide(state, snapshot(now, used), settings(), now)
            self.assertEqual([event["level"] for event in events], expected)
            self.assertEqual(state, before)
            state = updated
        _, first = decide({}, snapshot(NOW, 90), settings(thresholds=[80, 95, 95]), NOW)
        events, _ = decide(first, snapshot(NOW, 96), settings(thresholds=[80, 95, 95]), NOW)
        self.assertEqual([event["level"] for event in events], [95])
        self.assertEqual(events[0]["provider"], "Claude Code")
        self.assertEqual(events[0]["window"], "5-hour limit")

    def test_reset_after_high_use_and_rearm_in_new_period(self):
        end = NOW + timedelta(minutes=5)
        for prior, expected in ((90, ["reset"]), (50, ["reset"]), (49, [])):
            with self.subTest(prior=prior):
                _, state = decide({}, snapshot(NOW, prior, reset=end), settings(), NOW)
                now = end + timedelta(minutes=1)
                new = end + timedelta(hours=5)
                rollover = snapshot(now, 0, reset=new)
                events, state = decide(state, rollover, settings(), now)
                self.assertEqual([event["kind"] for event in events], expected)
                self.assertEqual(decide(state, rollover, settings(), now)[0], [])
                events, _ = decide(state, snapshot(now, 90, reset=new), settings(), now)
                self.assertEqual([event["level"] for event in events], [70, 90])

    def test_future_reset_revision_and_older_samples_do_not_rearm(self):
        _, state = decide({}, snapshot(NOW, 65), settings(), NOW)
        later = NOW + timedelta(minutes=1)
        _, state = decide(state, snapshot(later, 90), settings(), later)
        self.assertEqual(decide(state, snapshot(NOW, 65), settings(), later), ([], state))
        updated = snapshot(later, 90, reset=NOW + timedelta(hours=6))
        self.assertEqual(decide(state, updated, settings(), later)[0], [])

    def test_forecast_horizon_cap_cannot_trigger_early_warning(self):
        from quotacore.forecast import attach_forecasts

        reset = NOW + timedelta(days=51)
        current = attach_forecasts(snapshot(NOW, 50, reset=reset, length=100 * 1440), NOW, [])
        window = current["providers"][0]["windows"][0]
        self.assertEqual(window["forecast"]["minutes_to_limit"], 30 * 1440)
        events, _ = decide({}, current, settings(forecast_lead_minutes=7 * 1440), NOW)
        self.assertEqual(events, [])
        self.assertEqual([e["kind"] for e in decide({}, current, settings(forecast_lead_minutes=1440), NOW)[0]],
                         ["forecast"])

    def test_forecast_requires_valid_fresh_exhaustion_and_lead(self):
        good = {"method": "recent", "minutes_to_limit": 30, "will_last": False,
                "computed_at": NOW.isoformat()}
        for fields, lead, expected in (({}, 30, ["forecast"]), ({}, 31, []),
                                        ({"method": "other"}, 30, []), ({"will_last": True}, 30, []),
                                        ({"minutes_to_limit": None}, 30, []),
                                        ({"minutes_to_limit": 90}, 0, []),
                                        ({"computed_at": (NOW - timedelta(hours=1)).isoformat()}, 30, [])):
            with self.subTest(fields=fields, lead=lead):
                current = snapshot(NOW, 60, reset=NOW + timedelta(hours=1), forecast=good | fields)
                opts = settings(forecast_lead_minutes=lead)
                events, state = decide({}, current, opts, NOW)
                self.assertEqual([event["kind"] for event in events], expected)
                self.assertEqual(decide(state, current, opts, NOW)[0], [])

    def test_unused_quota_boundaries_and_period_dedup(self):
        for length, remaining, used, expected in ((1439, 600, 49, []), (1440, 1440, 49, ["use_or_lose"]),
                                                   (10080, 1441, 10, []), (10080, 100, 50, [])):
            with self.subTest(length=length, remaining=remaining, used=used):
                current = snapshot(NOW, used, length=length, reset=NOW + timedelta(minutes=remaining))
                events, state = decide({}, current, settings(), NOW)
                self.assertEqual([event["kind"] for event in events], expected)
                self.assertEqual(decide(state, current, settings(), NOW)[0], [])

    def test_forecast_minutes_are_relative_to_its_computation_time(self):
        then = NOW - timedelta(minutes=5)
        forecast = {"method": "recent", "minutes_to_limit": 30, "will_last": False,
                    "computed_at": then.isoformat()}
        current = snapshot(NOW, 60, reset=NOW + timedelta(minutes=55), forecast=forecast)
        events, _ = decide({}, current, settings(), NOW)
        self.assertEqual([event["kind"] for event in events], ["forecast"])

    def test_stale_cached_estimated_unknown_and_hidden_data_never_fire(self):
        _, state = decide({}, snapshot(NOW, 60), settings(), NOW)
        variants = [
            (snapshot(NOW, 100, provider={"state": "STALE"}), {}),
            (snapshot(NOW, 100, provider={"cached": True}), {}),
            (snapshot(NOW, 100, provider={"source": "cache"}), {}),
            (snapshot(NOW, 100, provider={"captured_at": (NOW - timedelta(minutes=11)).isoformat()}), {}),
            (snapshot(NOW, 100, estimated=True), {}),
            (snapshot(NOW, 100, resets_at=NOW.isoformat()), {}),
            (snapshot(NOW, None), {}),
            (snapshot(NOW, 100, hidden_by_default=True), {}),
            (snapshot(NOW, 100, pool={"id": "extra"}), {}),
            (snapshot(NOW, 100), {"hiddenProviders": ["claude"]}),
            (snapshot(NOW, 100), {"hiddenProviders": ["claude~main"]}),
            (snapshot(NOW, 100), {"limitVisibility": {"claude/main": False}, "showExtraWindows": True}),
        ]
        for data, visibility in variants:
            with self.subTest(data=data, visibility=visibility):
                self.assertEqual(decide(state, data, settings() | visibility, NOW), ([], state))
        extra = {"pool": {"id": "extra"}, "hidden_by_default": True}
        opts = settings() | {"limitVisibility": {"claude/extra": True}}
        _, visible_state = decide({}, snapshot(NOW, 60, **extra), opts, NOW)
        self.assertEqual([e["level"] for e in decide(visible_state, snapshot(NOW, 100, **extra), opts, NOW)[0]],
                         [70, 90, 100])

    def test_secondary_widget_can_make_a_hidden_pool_eligible_for_alerts(self):
        extra = {"pool": {"id": "extra"}, "hidden_by_default": True}
        opts = settings() | {"showExtraWindows": False, "widgets": [
            {"id": "secondary", "overrides": {"showExtraWindows": True}}
        ]}
        _, state = decide({}, snapshot(NOW, 65, **extra), opts, NOW)
        later = NOW + timedelta(seconds=1)
        events, _ = decide(state, snapshot(later, 72, **extra), opts, later)
        self.assertEqual([event["level"] for event in events], [70])

    def test_quiet_hours_drop_other_events_and_defer_only_still_full_limit(self):
        local = timezone(timedelta(hours=2))
        before = NOW.replace(hour=21).astimezone(local)
        morning = (before + timedelta(hours=8)).replace(minute=0)
        end = morning + timedelta(hours=4)
        opts = settings(quiet_start="22:00", quiet_end="07:00")
        _, state = decide({}, snapshot(before, 60, reset=end), opts, before)
        nighttime = before + timedelta(hours=3)
        events, pending = decide(state, snapshot(nighttime, 100, reset=end), opts, nighttime)
        self.assertEqual(events, [])
        self.assertTrue(next(iter(pending.values()))["pending_100"])
        events, restored = decide(pending, snapshot(morning, 100, reset=end), opts, morning)
        self.assertEqual([event["level"] for event in events], [100])
        self.assertEqual(decide(restored, snapshot(morning, 100, reset=end), opts, morning)[0], [])
        _, lowered = decide(pending, snapshot(nighttime, 99, reset=end), opts, nighttime)
        self.assertEqual(decide(lowered, snapshot(morning, 99, reset=end), opts, morning)[0], [])
        daytime = settings(quiet_start="11:00", quiet_end="13:00")
        _, state = decide({}, snapshot(NOW, 60), daytime, NOW)
        self.assertEqual(decide(state, snapshot(NOW, 90), daytime, NOW)[0], [])

    def test_quiet_hours_consume_forecast_and_unused_events_and_drop_reset(self):
        opts = settings(quiet_start="11:59", quiet_end="12:01")
        close = NOW + timedelta(seconds=30)
        forecast = {"method": "window_avg", "minutes_to_limit": 10, "will_last": False,
                    "computed_at": NOW.isoformat()}
        _, high = decide({}, snapshot(NOW - timedelta(minutes=2), 80, reset=close), opts, NOW - timedelta(minutes=2))
        later = NOW + timedelta(seconds=45)
        window = {"reset": NOW + timedelta(hours=2), "length": 1440, "forecast": forecast}
        events, state = decide(high, snapshot(later, 40, **window), opts, later)
        self.assertEqual(events, [])
        self.assertEqual(set(next(iter(state.values()))["fired"]), {"forecast", "use_or_lose"})
        later += timedelta(minutes=1)
        self.assertEqual(decide(state, snapshot(later, 40, **window), opts, later)[0], [])


class StorageTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        env = patch.dict(os.environ, {"QUOTACORE_HOME": temporary.name,
                                      "QUOTACORE_DESKTOP_SETTINGS": str(self.root / "settings.json")})
        env.start()
        self.addCleanup(env.stop)

    def test_failed_webhook_is_retried_without_repeating_successes_or_dropping_thresholds(self):
        now = datetime.now().astimezone()
        end = now + timedelta(hours=1)
        options = settings(forecast=False, webhook={"enabled": True})
        (self.root / "settings.json").write_text(json.dumps(options))
        with patch.object(cli, "collect", return_value=snapshot(now, 60, reset=end)):
            cli.write_snapshot([])
        with patch.object(cli, "collect", return_value=snapshot(now, 100, reset=end)):
            initial = []
            cli.write_snapshot(initial)
            with patch.object(delivery, "send_desktop", return_value=True) as desktop, \
                    patch.object(delivery, "_webhook_target", return_value=("https://example.test", None)), \
                    patch.object(delivery, "send_webhook", side_effect=[False, True, True, True]) as webhook:
                self.assertFalse(delivery.deliver(initial)["results"]["webhook"])
                retry = []
                cli.write_snapshot(retry)
                self.assertEqual([event["level"] for event in retry], [70])
                self.assertTrue(delivery.deliver(retry)["results"]["webhook"])
                self.assertEqual(desktop.call_count, 3)
                bodies = [delivery.webhook_payload(call.args[2], "json") for call in webhook.call_args_list]
                self.assertEqual([body["level"] for body in bodies], [70, 90, 100, 70])
            drained = []
            cli.write_snapshot(drained)
            self.assertEqual(drained, [])

    def test_default_off_and_write_preserves_state_and_separates_delivery(self):
        now = datetime.now().astimezone()
        initial, increased = snapshot(now, 60, reset=now + timedelta(hours=1)), snapshot(now, 90, reset=now + timedelta(hours=1))
        with patch.object(cli, "collect", return_value=initial), patch.object(delivery, "spawn_delivery") as spawn:
            cli.write_snapshot()
            self.assertFalse((self.root / STATE_FILE).exists())
            spawn.assert_not_called()
            (self.root / "settings.json").write_text(json.dumps(settings(forecast=False)))
            cli.write_snapshot()
            spawn.assert_not_called()
        with patch.object(cli, "collect", return_value=increased), patch.object(delivery, "spawn_delivery") as spawn:
            batch = []
            cli.write_snapshot(batch)
            spawn.assert_not_called()
            self.assertEqual([event["level"] for event in batch], [70, 90])
        if os.name != "nt":
            self.assertEqual((self.root / STATE_FILE).stat().st_mode & 0o777, 0o600)
        self.assertEqual(list(self.root.glob("*.tmp")), [])

    def test_concurrent_refresh_and_dry_run(self):
        now = datetime.now().astimezone()
        end = now + timedelta(hours=1)
        current = snapshot(now, 100, reset=end)
        (self.root / "settings.json").write_text(json.dumps(settings()))
        record_refresh(snapshot(now, 50, reset=end), now)
        (self.root / "snapshot.json").write_text(json.dumps(current))
        previous = (self.root / STATE_FILE).read_bytes()
        output = io.StringIO()
        with contextlib.redirect_stdout(output), patch.object(delivery, "send_desktop") as send:
            self.assertEqual(cli.main(["notify", "--dry-run"]), 0)
            send.assert_not_called()
        self.assertEqual([event["level"] for event in json.loads(output.getvalue())], [70, 90, 100])
        self.assertEqual((self.root / STATE_FILE).read_bytes(), previous)
        with ThreadPoolExecutor(max_workers=2) as pool:
            batches = list(pool.map(lambda _: record_refresh(current, now), range(2)))
        self.assertEqual(sorted(len(batch) for batch in batches), [0, 3])

    def test_private_secret_status_failure_log_and_desktop_test_with_master_off(self):
        url = "https://example.test/hidden-token"
        path = self.root / "secrets.json"
        path.write_text('{"claude":"other-key"}')
        self.assertTrue(delivery.set_webhook(url))
        self.assertFalse(delivery.set_webhook("http://example.test/rejected"))
        saved = json.loads(path.read_text())
        target = saved.pop(delivery.WEBHOOK_TARGET_KEY)
        self.assertEqual(saved, {"claude": "other-key", delivery.WEBHOOK_KEY: url})
        self.assertNotIn("hidden", target)
        if os.name != "nt":
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            self.assertEqual(cli.main(["notify", "--webhook-status"]), 0)
        self.assertEqual(json.loads(output.getvalue()), {"saved": True})
        (self.root / "settings.json").write_text(json.dumps(settings(enabled=False, webhook={"enabled": True})))
        with patch.object(delivery, "send_desktop", return_value=True) as desktop, \
                patch.object(delivery, "send_webhook", return_value=False) as webhook:
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                self.assertEqual(cli.main(["notify", "--test"]), 1)
            desktop.assert_called_once_with(delivery.TEST_EVENT)
            webhook.assert_called_once()
            self.assertNotIn(url, stderr.getvalue())
            self.assertIn("test webhook notification failed", stderr.getvalue())
        self.assertTrue(delivery.set_webhook(None))
        self.assertEqual(json.loads(path.read_text()), {"claude": "other-key"})

    def test_pending_webhook_alert_stays_with_its_destination(self):
        first, second = "https://first.test/a", "https://second.test/b"
        changes = {
            "same URL saved again": ([first], [(first, 70), (first, 70), (first, 90)]),
            "replaced": ([second], [(first, 70), (second, 90)]),
            "removed, then replaced": ([None, second], [(first, 70), (second, 90)]),
        }
        (self.root / "settings.json").write_text(json.dumps(settings(forecast=False, webhook={"enabled": True})))
        now = datetime.now().astimezone()
        end = now + timedelta(hours=1)
        for name, (urls, expected) in changes.items():
            with self.subTest(name):
                for path in self.root.glob("notification-*"):
                    path.unlink()
                delivery.set_webhook(None)
                self.assertTrue(delivery.set_webhook(first))
                sent = []

                def send(url, _kind, event):
                    sent.append((url, event["level"]))
                    return len(sent) > 1

                with patch.object(delivery, "send_desktop", return_value=True) as desktop, \
                        patch.object(delivery, "send_webhook", side_effect=send):
                    record_refresh(snapshot(now, 60, reset=end), now)
                    record_refresh(snapshot(now, 72, reset=end), now)
                    delivery.deliver(pending_events())
                    self.assertNotIn("first.test", (self.root / STATE_FILE).read_text())
                    for url in urls:
                        self.assertTrue(delivery.set_webhook(url))
                    record_refresh(snapshot(now, 91, reset=end), now)
                    delivery.deliver(pending_events())
                self.assertEqual(sorted(sent), sorted(expected))
                self.assertEqual([call.args[0]["level"] for call in desktop.call_args_list], [70, 90])
                self.assertEqual(pending_events(), [])

    def pending_retries(self, *followup, **changes):
        """Fail one webhook alert at 100%, then return what desktop and webhook get after later refreshes."""
        start = datetime.now().astimezone()
        end = start + timedelta(minutes=5)
        opts = settings(webhook={"enabled": True}, thresholds=[100], forecast=False)
        for path in self.root.glob("notification-*"):
            path.unlink()
        (self.root / "settings.json").write_text(json.dumps(opts))
        with patch.object(delivery, "send_desktop", return_value=True) as desktop, \
                patch.object(delivery, "_webhook_target", return_value=("https://example.test", None)), \
                patch.object(delivery, "send_webhook", return_value=False) as webhook:
            record_refresh(snapshot(start, 60, reset=end), start)
            record_refresh(snapshot(start, 100, reset=end), start)
            delivery.deliver(pending_events())
            desktop.reset_mock()
            webhook.reset_mock()
            (self.root / "settings.json").write_text(json.dumps(opts | changes))
            for minutes, used, reset in followup:
                now = start + timedelta(minutes=minutes)
                current = (snapshot(now, used, resets_at=None) if reset is None
                           else snapshot(now, used, reset=end + timedelta(minutes=reset)))
                record_refresh(current, now)
            delivery.deliver(pending_events())
            return [[call.args[-1]["kind"] for call in channel.call_args_list] for channel in (desktop, webhook)]

    def test_new_period_drops_undelivered_alerts_of_the_old_one(self):
        self.assertEqual(self.pending_retries((4, 100, 0)), [[], ["threshold"]])
        self.assertEqual(self.pending_retries((6, 2, 300)), [["reset"], ["reset"]])
        # The new deadline is not known yet, but usage already fell.
        self.assertEqual(self.pending_retries((6, 2, None)), [[], []])
        self.assertEqual(self.pending_retries((6, 2, None), (7, 2, 300)), [["reset"], ["reset"]])
        self.assertEqual(self.pending_retries((6, 100, None)), [[], ["threshold"]])
        # The deadline moved before it passed, so the reading still belongs to the same period.
        self.assertEqual(self.pending_retries((4, 100, 60), (6, 100, 60)), [[], ["threshold"]])

    def test_hiding_a_limit_everywhere_drops_its_undelivered_alerts(self):
        hidden = {"limitVisibility": {"claude/main": False}}
        shown = {"limitVisibility": {"claude/main": True}}
        for changes, expected in (
                (hidden, []),
                ({"hiddenProviders": ["claude"]}, []),
                ({"hiddenProviders": ["claude~main"]}, []),
                (hidden | {"widgets": [{"overrides": shown}]}, ["threshold"]),
                (shown, ["threshold"])):
            with self.subTest(changes=changes):
                self.assertEqual(self.pending_retries((1, 100, 0), **changes), [[], expected])

    def test_hiding_after_refresh_before_delivery_drops_queued_alert(self):
        now = datetime.now().astimezone()
        end = now + timedelta(hours=1)
        options = settings(thresholds=[100], forecast=False)
        path = self.root / "settings.json"
        path.write_text(json.dumps(options))
        record_refresh(snapshot(now, 60, reset=end), now)
        record_refresh(snapshot(now, 100, reset=end), now)
        events = pending_events()
        self.assertEqual(len(events), 1)
        path.write_text(json.dumps(options | {"hiddenProviders": ["claude"]}))
        with patch.object(delivery, "send_desktop") as desktop:
            delivery.deliver(events)
            desktop.assert_not_called()
        self.assertEqual(pending_events(), [])

    def test_hiding_during_desktop_delivery_prevents_webhook_delivery(self):
        now = datetime.now().astimezone()
        end = now + timedelta(hours=1)
        options = settings(thresholds=[100], forecast=False, webhook={"enabled": True})
        path = self.root / "settings.json"
        path.write_text(json.dumps(options))
        record_refresh(snapshot(now, 60, reset=end), now)
        record_refresh(snapshot(now, 100, reset=end), now)

        def hide(_):
            path.write_text(json.dumps(options | {"hiddenProviders": ["claude"]}))
            return True

        with patch.object(delivery, "send_desktop", side_effect=hide), \
                patch.object(delivery, "_webhook_target", return_value=("https://example.test", None)), \
                patch.object(delivery, "send_webhook") as webhook:
            delivery.deliver(pending_events())
            webhook.assert_not_called()
        self.assertEqual(pending_events(), [])

    def test_live_refresh_can_alert_after_clock_rewind_without_replacing_newer_snapshot(self):
        end = NOW + timedelta(hours=5)
        (self.root / "settings.json").write_text(json.dumps(settings()))
        with patch.object(cli, "datetime", wraps=datetime) as clock:
            clock.now.return_value = NOW
            with patch.object(cli, "collect", return_value=snapshot(NOW, 62, reset=end)):
                cli.write_snapshot([])
            rewound = NOW - timedelta(hours=1)
            clock.now.return_value = rewound
            batch = []
            with patch.object(cli, "collect", return_value=snapshot(rewound, 73, reset=end)):
                published = cli.write_snapshot(batch)
        self.assertEqual(published["providers"][0]["captured_at"], NOW.isoformat())
        self.assertEqual([event["level"] for event in batch], [70])

    def test_corrupted_primary_does_not_repeat_a_delivered_alert(self):
        now = datetime.now().astimezone()
        current = snapshot(now, 10, reset=now + timedelta(hours=6), length=10080)
        (self.root / "settings.json").write_text(json.dumps(settings()))
        path = self.root / STATE_FILE
        with patch.object(cli, "collect", return_value=current), \
                patch.object(delivery, "send_desktop", return_value=True) as delivered:
            initial = []
            cli.write_snapshot(initial)
            self.assertEqual([event["kind"] for event in initial], ["use_or_lose"])
            delivery.deliver(initial)
            for _ in range(2):
                path.write_text('{"truncated"')
                batch = []
                cli.write_snapshot(batch)
                self.assertEqual(batch, [])
            backup = path.with_name("notification-state.backup.json")
            backup.write_text('{"truncated"')
            cli.write_snapshot(batch)
            self.assertEqual(batch, [])
            self.assertEqual(delivered.call_count, 1)

    def test_pre_change_notification_state_keeps_baseline_and_fired_events(self):
        now = datetime.now().astimezone()
        end = now + timedelta(hours=6)
        (self.root / "settings.json").write_text(json.dumps(settings()))
        state = {json.dumps(["claude", "main", "five"]): {
            "used": 62, "captured": (now - timedelta(minutes=1)).isoformat(),
            "reset": end.isoformat(), "pending_100": False, "fired": ["use_or_lose"]}}
        path = self.root / STATE_FILE
        path.write_text(json.dumps(state))
        result = record_refresh(snapshot(now, 72, reset=end), now)
        self.assertEqual([event["level"] for event in result], [70])
        migrated = json.loads(path.read_text())
        self.assertNotIn(next(iter(state)), migrated)
        self.assertIn("use_or_lose", next(row["fired"] for row in migrated.values()
                                         if isinstance(row, dict) and "fired" in row))

    def test_failures_logged_once_until_recovery(self):
        self.assertEqual(delivery._failures({"desktop": False, "webhook": False}), ["desktop", "webhook"])
        self.assertEqual(delivery._failures({"desktop": False, "webhook": False}), [])
        self.assertEqual(delivery._failures({"desktop": True}), [])
        self.assertEqual(delivery._failures({"desktop": False, "webhook": False}), ["desktop"])


class WebhookTests(unittest.TestCase):
    def setUp(self):
        received, slow = [], threading.Event()
        self.received = received

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def do_POST(self):
                data = self.rfile.read(int(self.headers["Content-Length"]))
                received.append((self.path, self.headers["Content-Type"], json.loads(data)))
                if self.path.startswith("/redirect"):
                    self.send_response(307)
                    self.send_header("Location", "http://127.0.0.1:%s/other-host" % self.server.server_port)
                elif self.path.startswith("/slow"):
                    slow.wait(2)
                    self.send_response(200)
                else:
                    self.send_response(204)
                try:
                    self.end_headers()
                except OSError:
                    return

        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.endpoint = f"http://localhost:{server.server_port}"
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.addCleanup(slow.set)
        threading.Thread(target=server.serve_forever, daemon=True).start()

    def test_payload_shapes_and_account_privacy(self):
        event = delivery.TEST_EVENT | {"kind": "threshold", "level": 90,
                                      "account": "Hidden Account", "email": "private@example.test"}
        for format in ("json", "slack", "discord"):
            self.assertTrue(delivery.send_webhook(self.endpoint + "/" + format, format, event))
        for (path, content_type, payload), expected in zip(self.received,
                ({"provider", "window", "used_percent", "resets_at", "kind", "level"}, {"text"}, {"content"})):
            self.assertEqual(content_type, "application/json")
            self.assertEqual(set(payload), expected, path)
            self.assertNotIn("Hidden Account", json.dumps(payload))
            self.assertNotIn("private@example.test", json.dumps(payload))

    def test_reject_insecure_and_credentials_and_do_not_follow_redirects(self):
        for url in ("http://example.test/path", "http://localhost.example.test/path",
                    "https://user:pass@example.test", "file:///tmp/x", "https://example.test/\n"):
            self.assertFalse(delivery.send_webhook(url, "json", delivery.TEST_EVENT))
        self.assertFalse(delivery.send_webhook(self.endpoint + "/redirect", "json", delivery.TEST_EVENT))
        self.assertEqual([row[0] for row in self.received], ["/redirect"])

    def test_timeout_does_not_retry_or_log_url(self):
        self.assertEqual(delivery.WEBHOOK_TIMEOUT, 5)
        stderr = io.StringIO()
        with patch.object(delivery, "WEBHOOK_TIMEOUT", .15), contextlib.redirect_stderr(stderr):
            start = time.monotonic()
            self.assertFalse(delivery.send_webhook(self.endpoint + "/slow-secret-token", "json", delivery.TEST_EVENT))
            self.assertLess(time.monotonic() - start, 1)
        self.assertEqual([row[0] for row in self.received], ["/slow-secret-token"])
        self.assertEqual(stderr.getvalue(), "")


class SettingsResolutionTests(unittest.TestCase):
    def test_both_cli_settings_readers_use_aliases_and_home_fallback(self):
        from quotacore import notifications, paths

        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "settings.json"
            expected = {"privacy": {"hide_account": True}, "notifications": {"enabled": True}}
            path.write_text(json.dumps(expected))
            for alias in ("AI_USAGE_DESKTOP_SETTINGS", "QUOTACORE_DESKTOP_SETTINGS", None):
                env = {"QUOTACORE_HOME": directory}
                if alias is not None:
                    env[alias] = str(path.with_name("override.json"))
                    path.with_name("override.json").write_text(path.read_text())
                    path.unlink(missing_ok=True)
                with self.subTest(alias=alias), patch.dict(os.environ, env, clear=True):
                    self.assertEqual(paths.desktop_settings(), expected)
                    self.assertEqual(notifications.desktop_settings(), expected)
                path.write_text(json.dumps(expected))


if __name__ == "__main__":
    unittest.main()
