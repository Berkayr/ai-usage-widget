"""Gives the Python core the fixed clock and local server that the Rust core reads natively."""
import datetime as _datetime
import http.client as _client
import os
import time as _time
import urllib.request as _request

NOW = float(os.environ["QUOTACORE_TEST_NOW"])
SERVER = os.environ["QUOTACORE_TEST_HTTP"]
_real_datetime, _real_opener, _real_gmtime = _datetime.datetime, _request.build_opener, _time.gmtime


class FixedDatetime(_real_datetime):
    @classmethod
    def now(cls, tz=None):
        return cls.fromtimestamp(NOW, tz)


class FixedDate(_datetime.date):
    @classmethod
    def today(cls):
        return cls.fromtimestamp(NOW)


_datetime.datetime, _datetime.date = FixedDatetime, FixedDate
_time.time = lambda: NOW
_time.gmtime = lambda seconds=None: _real_gmtime(NOW if seconds is None else seconds)


def _build_opener(*handlers):
    opener = _real_opener(*handlers)
    real_open = opener.open

    def open_local(request, *args, **kwargs):
        request.full_url = request.full_url.replace("https://", SERVER + "/", 1)
        return real_open(request, *args, **kwargs)

    opener.open = open_local
    return opener


class LocalConnection(_client.HTTPConnection):
    def __init__(self, host, *args, **kwargs):
        self._path = "/" + host
        super().__init__(SERVER.removeprefix("http://"), *args, **kwargs)

    def putrequest(self, method, url, *args, **kwargs):
        super().putrequest(method, self._path + url, *args, **kwargs)


_request.build_opener = _build_opener
_client.HTTPSConnection = LocalConnection
