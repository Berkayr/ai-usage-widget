from __future__ import annotations

import unittest
from datetime import datetime, timedelta, timezone
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from quotacore.bar import remaining
from quotacore.providers.common import timestamp

from quotacore.pace import calculate_pace, reset_events, window_length


NOW = datetime(2030, 1, 8, tzinfo=timezone.utc)


def fixture(used, *, minutes=10080, elapsed=.5, wid="weekly", state="OK"):
    reset = NOW + timedelta(minutes=minutes * (1 - elapsed))
    return {"providers": [{"id": "codex", "label": "Codex", "state": state, "stale": False,
                           "windows": [{"id": wid, "label": wid, "kind": "weekly" if minutes > 300 else "session",
                                        "used_percent": used, "window_minutes": minutes,
                                        "resets_at": reset.isoformat()}]}]}


class PaceTests(unittest.TestCase):
    def pace(self, snap, **kwargs):
        return calculate_pace(snap, now=NOW, **kwargs)["providers"][0]

    def test_behind_and_ahead_gap_math(self):
        self.assertEqual(self.pace(fixture(20))["windows"][0]["gap"], 25)
        self.assertEqual(self.pace(fixture(60))["windows"][0]["gap"], -15)

    def test_invalid_ceiling_uses_provider_default(self):
        snapshot = fixture(20)
        snapshot["providers"][0]["id"] = "gemini"
        for ceiling in (None, "invalid", "NaN", float("inf"), 10**400, True):
            with self.subTest(ceiling=ceiling):
                window = self.pace(snapshot, ceilings={"gemini": ceiling})["windows"][0]
                self.assertEqual((window["ceiling"], window["gap"]), (100, 30))
        for ceiling, expected in (("80", 80), (0, 0)):
            with self.subTest(ceiling=ceiling):
                window = self.pace(snapshot, ceilings={"gemini": ceiling})["windows"][0]
                self.assertEqual((window["ceiling"], window["gap"]), (expected, expected / 2 - 20))

    def test_malformed_snapshot_collections_do_not_hide_valid_pace(self):
        snapshot = fixture(20)
        for invalid in (None, 42, "invalid", {"weekly": []}):
            with self.subTest(collection="providers", invalid=invalid):
                report = calculate_pace({"providers": invalid}, now=NOW)
                self.assertEqual(report["providers"], [])
            with self.subTest(collection="windows", invalid=invalid):
                mixed = {"providers": [{"id": "claude", "state": "OK", "windows": invalid},
                                       *snapshot["providers"]]}
                report = calculate_pace(mixed, now=NOW)
                self.assertEqual(report, calculate_pace(snapshot, now=NOW))

    def test_usage_bounds_apply_before_pacing_math(self):
        for raw, bounded, profile in ((-5, 0, "SPARE"), (0, 0, "SPARE"),
                                      (100, 100, "SAVE"), (115, 100, "SAVE")):
            with self.subTest(raw=raw):
                result = self.pace(fixture(raw))
                self.assertEqual(result["profile"], profile)
                self.assertEqual(result["windows"][0]["used"], bounded)
                self.assertEqual(result["windows"][0]["gap"], 45 - bounded)

    def test_malformed_provider_state_does_not_hide_other_pace_profiles(self):
        valid = fixture(20)["providers"][0]
        for state in (["OK"], {"state": "OK"}):
            with self.subTest(state=state):
                invalid = dict(valid, id="claude", state=state, captured_at=NOW.isoformat())
                report = calculate_pace({"providers": [invalid, valid]}, now=NOW)
                self.assertEqual([(p["id"], p["profile"]) for p in report["providers"]],
                                 [("claude", "UNKNOWN"), ("codex", "SPARE")])

    def test_nonfinite_usage_is_excluded_from_pacing(self):
        for used in (float("nan"), float("inf"), float("-inf")):
            with self.subTest(used=used):
                self.assertEqual(calculate_pace(fixture(used), now=NOW)["providers"], [])

    def test_boolean_usage_does_not_change_the_profile(self):
        for value in (False, True):
            with self.subTest(value=value):
                snapshot = fixture(40)
                windows = snapshot["providers"][0]["windows"]
                windows.insert(0, {**windows[0], "id": "invalid", "used_percent": value})
                self.assertEqual(self.pace(snapshot), self.pace(fixture(40)))

    def test_inferred_window_length(self):
        self.assertEqual(window_length({"id": "primary", "kind": "session"}), 300)
        self.assertEqual(window_length({"id": "seven_day", "kind": "other"}), 10080)
        self.assertIsNone(window_length({"id": "opaque", "kind": "other"}))

    def test_invalid_explicit_lengths_fall_back_to_window_hint(self):
        for length in (True, .5, float("inf"), 1e308, 10**400):
            with self.subTest(length=length):
                snap = fixture(26, minutes=300, elapsed=1.1, wid="session")
                snap["providers"][0]["windows"][0]["window_minutes"] = length
                window = self.pace(snap)["windows"][0]
                self.assertEqual(window["window_minutes"], 300)
                self.assertEqual(window["used"], 0)
                self.assertAlmostEqual(window["elapsed"], .1)

    def test_spare_hysteresis_enter_and_exit(self):
        self.assertEqual(self.pace(fixture(25))["profile"], "SPARE")
        self.assertEqual(self.pace(fixture(41), previous_profiles={"codex": "SPARE"})["profile"], "NORMAL")
        self.assertEqual(self.pace(fixture(40), previous_profiles={"codex": "SPARE"})["profile"], "SPARE")

    def test_invalid_saved_profiles_do_not_break_report(self):
        snapshot = fixture(40)
        for profiles in (["SPARE"], "SPARE", 42, True):
            with self.subTest(profiles=profiles):
                self.assertEqual(self.pace(snapshot, previous_profiles=profiles), self.pace(snapshot))

    def test_last_call_and_weekly_save(self):
        self.assertEqual(self.pace(fixture(60, elapsed=.9))["profile"], "LAST_CALL")
        self.assertEqual(self.pace(fixture(90))["profile"], "SAVE")

    def test_short_window_brake(self):
        self.assertEqual(self.pace(fixture(87, minutes=300, elapsed=.3, wid="session"))["profile"], "SAVE")

    def test_unknown_length_and_stale_provider(self):
        opaque = fixture(20)
        opaque["providers"][0]["windows"][0].update(window_minutes=None, id="opaque", kind="other", label="opaque")
        result = self.pace(opaque)
        self.assertEqual(result["profile"], "UNKNOWN")
        self.assertEqual(result["windows"][0]["status"], "unknown")
        self.assertEqual(self.pace(fixture(20, state="STALE"))["profile"], "UNKNOWN")

    def test_recent_stale_snapshot_remains_usable_and_reports_age(self):
        snap = fixture(20, state="RATE_LIMITED")
        snap["providers"][0].update(stale=True, error="rate limited",
                                    captured_at=(NOW - timedelta(minutes=4)).isoformat())
        result = calculate_pace(snap, now=NOW, max_age_minutes=30)["providers"][0]
        self.assertNotEqual(result["profile"], "UNKNOWN")
        self.assertTrue(result["stale"])
        self.assertEqual(result["age_minutes"], 4)

    def test_old_or_undated_stale_snapshot_and_auth_stay_unknown(self):
        old = fixture(20, state="RATE_LIMITED")
        old["providers"][0].update(stale=True, captured_at=(NOW - timedelta(minutes=31)).isoformat())
        self.assertEqual(self.pace(old)["profile"], "UNKNOWN")
        undated = fixture(20, state="STALE")
        self.assertEqual(self.pace(undated)["profile"], "UNKNOWN")
        auth = fixture(20, state="AUTH_REQUIRED")
        auth["providers"][0].update(captured_at=NOW.isoformat())
        self.assertEqual(self.pace(auth)["profile"], "UNKNOWN")

    def test_future_capture_time_does_not_make_stale_quota_usable(self):
        snapshot = fixture(20, state="STALE")
        provider = snapshot["providers"][0]
        provider.update(stale=True, captured_at=(NOW + timedelta(days=1)).isoformat())
        for age, profile in ((None, "UNKNOWN"), (31, "UNKNOWN"), (4, "SPARE")):
            with self.subTest(age=age):
                provider["last_success_at"] = None if age is None else (NOW - timedelta(minutes=age)).isoformat()
                report = self.pace(snapshot)
                self.assertEqual(report["profile"], profile)
                if profile == "SPARE":
                    self.assertEqual(report["age_minutes"], age)

    def test_expired_window_rolls_usage_and_reset_forward(self):
        snap = fixture(26.8, minutes=300, elapsed=1, wid="session")
        snap["providers"][0]["windows"][0]["resets_at"] = (NOW - timedelta(minutes=30)).isoformat()
        window = self.pace(snap)["windows"][0]
        self.assertTrue(window["rolled"])
        self.assertEqual(window["used"], 0)
        self.assertAlmostEqual(window["elapsed"], .1, places=3)
        self.assertEqual(datetime.fromisoformat(window["resets_at"]), NOW + timedelta(minutes=270))

    def test_session_rolls_over_at_the_exact_reset_time(self):
        snapshot = fixture(87, minutes=300, elapsed=1, wid="session")
        before = calculate_pace(snapshot, now=NOW - timedelta(microseconds=1))["providers"][0]
        self.assertEqual(before["profile"], "SAVE")
        self.assertNotIn("rolled", before["windows"][0])
        current = self.pace(snapshot)
        window = current["windows"][0]
        self.assertEqual((current["profile"], window["used"], window["hours_left"]), ("NORMAL", 0, 5))
        self.assertTrue(window["rolled"])
        self.assertEqual(datetime.fromisoformat(window["resets_at"]), NOW + timedelta(hours=5))

    def test_rollover_past_last_representable_date_is_unknown(self):
        now = datetime(9999, 12, 30, tzinfo=timezone.utc)
        snapshot = fixture(40)
        windows = snapshot["providers"][0]["windows"]
        windows[0]["resets_at"] = (now - timedelta(hours=1)).isoformat()
        windows.append({**windows[0], "id": "session", "kind": "session",
                        "window_minutes": 300, "used_percent": 50,
                        "resets_at": (now + timedelta(hours=2)).isoformat()})
        provider = calculate_pace(snapshot, now=now)["providers"][0]
        weekly, session = provider["windows"]
        self.assertEqual(provider["profile"], "NORMAL")
        self.assertEqual((weekly["status"], weekly["used"], weekly["resets_at"]),
                         ("unknown", 40, windows[0]["resets_at"]))
        self.assertEqual((session["status"], session["used"]), ("known", 50))

    def test_reset_event_records_last_used_and_unused(self):
        old = calculate_pace(fixture(20), now=NOW)
        updated = fixture(3)
        updated["providers"][0]["windows"][0]["resets_at"] = (NOW + timedelta(days=7)).isoformat()
        event = reset_events(calculate_pace(updated, now=NOW), old)[0]
        self.assertEqual(event["event"], "reset")
        self.assertEqual(event["last_used_percent"], 20)
        self.assertEqual(event["unused"], 70)

    def test_reset_time_jitter_is_not_a_reset(self):
        def reported(reset):
            window = {"id": "five_hour", "used": 40, "ceiling": 90, "resets_at": reset}
            return {"providers": [{"id": "claude", "windows": [window]}]}

        old = reported("2026-07-16T15:00:00.120000+00:00")
        self.assertEqual(reset_events(reported("2026-07-16T15:00:00.480000+00:00"), old), [])
        self.assertEqual(reset_events(reported("2026-07-16T15:01:00+00:00"), old), [])
        self.assertEqual(len(reset_events(reported("2026-07-16T20:00:00+00:00"), old)), 1)

    def test_corrupt_reset_history_does_not_hide_other_events(self):
        old = calculate_pace(fixture(20), now=NOW)
        current = calculate_pace(fixture(3, elapsed=0), now=NOW)
        old_windows = old["providers"][0]["windows"]
        current_windows = current["providers"][0]["windows"]
        old_window, current_window = old_windows[0], current_windows[0]
        for prefix, bad_field in (
            ("date", {"resets_at": 5}),
            ("used", {"used": None}),
            ("ceiling", {"ceiling": "NaN"}),
            ("unused", {"ceiling": 1e308, "used": -1e308}),
        ):
            old_windows.insert(0, {**old_window, "id": prefix, **bad_field})
            current_windows.insert(0, {**current_window, "id": prefix})
        old_windows[:0] = [None, {**old_window, "id": []}]
        old["providers"][:0] = [None, {"id": "claude", "windows": None}]
        events = reset_events(current, old)
        self.assertEqual([(event["window"], event["unused"]) for event in events],
                         [("weekly", 70)])

    def test_invalid_capture_time_uses_last_success(self):
        snapshot = fixture(20, state="STALE")
        snapshot["providers"][0].update(captured_at=42, last_success_at=NOW.isoformat())
        result = self.pace(snapshot)
        self.assertEqual(result["profile"], "SPARE")
        self.assertEqual(result["age_minutes"], 0)

    def test_invalid_reset_time_skips_only_its_window(self):
        snapshot = fixture(20)
        windows = snapshot["providers"][0]["windows"]
        windows.insert(0, {**windows[0], "id": "broken", "resets_at": {"time": "invalid"}})
        self.assertEqual([window["id"] for window in self.pace(snapshot)["windows"]], ["weekly"])

    def test_custom_ceiling_accepts_numeric_strings(self):
        result = self.pace(fixture(20), ceilings={"codex": "80"})
        self.assertEqual(result["windows"][0]["ceiling"], 80)
        self.assertEqual(result["windows"][0]["gap"], 20)



class ResetTimeTests(unittest.TestCase):
    def test_local_midnight_can_be_on_the_previous_utc_day(self):
        reset = timestamp("2030-01-08T00:00:00+02:00")
        self.assertEqual(reset, "2030-01-07T22:00:00+00:00")
        now = datetime.fromisoformat("2030-01-07T23:45:00+02:00")
        self.assertEqual(remaining(reset, now), "0h15")
        self.assertEqual(remaining(reset, now + timedelta(minutes=15)), "Reset due")

    def test_spring_gap_and_autumn_fold_use_elapsed_time(self):
        try:
            zone = ZoneInfo("Europe/Warsaw")
        except ZoneInfoNotFoundError:
            self.skipTest("Europe/Warsaw time-zone data is unavailable")
        cases = [
            (datetime(2026, 3, 29, 1, 45, tzinfo=zone),
             datetime(2026, 3, 29, 3, 15, tzinfo=zone), "2026-03-29T01:15:00+00:00"),
            (datetime(2026, 10, 25, 2, 45, tzinfo=zone),
             datetime(2026, 10, 25, 2, 15, tzinfo=zone, fold=1), "2026-10-25T01:15:00+00:00"),
        ]
        for now, reset, expected_utc in cases:
            with self.subTest(now=now, reset=reset):
                normalized = timestamp(reset.isoformat())
                self.assertEqual(normalized, expected_utc)
                self.assertEqual(remaining(normalized, now), "0h30")
                snap = fixture(25, minutes=300, wid="session")
                snap["providers"][0]["windows"][0]["resets_at"] = normalized
                window = calculate_pace(snap, now=now)["providers"][0]["windows"][0]
                self.assertEqual(window["hours_left"], 0.5)
                self.assertEqual(window["elapsed"], 0.9)

    def test_expired_reset_rolls_over_multiple_windows(self):
        snap = fixture(42, minutes=300, wid="session")
        reset = "2030-01-07T18:30:00+02:00"
        snap["providers"][0]["windows"][0]["resets_at"] = reset
        self.assertEqual(remaining(reset, NOW), "Reset due")
        window = calculate_pace(snap, now=NOW)["providers"][0]["windows"][0]
        self.assertTrue(window["rolled"])
        self.assertEqual(window["used"], 0)
        self.assertEqual(window["hours_left"], 2.5)
        self.assertEqual(datetime.fromisoformat(window["resets_at"]), NOW + timedelta(hours=2.5))
if __name__ == "__main__":
    unittest.main()
