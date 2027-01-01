"""Every request to another server: one that fails for a moment is asked again."""

import http.client
import sys
import time
import urllib.error
import urllib.request


def patiently(ask, waits=(5, 30, 120)):
    """What `ask` gives, asked again after each of the `waits` where the network fails. That there is no such page, or
    no newer one, is an answer."""
    for wait in (*waits, None):
        try:
            return ask()
        except (OSError, http.client.HTTPException) as why:
            if wait is None or isinstance(why, urllib.error.HTTPError) and why.code in (304, 404, 410):
                raise
            print(f"{type(why).__name__}: {why}, again in {wait} s", file=sys.stderr)
            time.sleep(wait)


def read(request, timeout=60, most=None):
    """`(the bytes, the answer)` of an address or a request, `most` bytes at most. A network of mirrors names another
    one the next time."""

    def ask():
        with urllib.request.urlopen(request, timeout=timeout) as answer:
            return answer.read(most), answer

    try:
        return patiently(ask, (2, 8))
    except http.client.HTTPException as cut:
        raise OSError(f"{type(cut).__name__}: {cut}") from cut


def opened(request, timeout=60):
    """The open answer. One that leads elsewhere is followed without the request's headers, which hold a token."""
    try:
        return urllib.request.build_opener(NoRedirect).open(request, timeout=timeout)
    except urllib.error.HTTPError as moved:
        if moved.code not in (301, 302, 307, 308):
            raise
        return urllib.request.urlopen(moved.headers["Location"], timeout=timeout)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *_):
        return None
