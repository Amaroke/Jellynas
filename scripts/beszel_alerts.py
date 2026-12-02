import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request

REPLACED_PREFIXES = ("discord://",)
ALERT_MINUTES = 10


def request(method, url, body=None, token=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = token
    data = json.dumps(body).encode() if body is not None else None
    with urllib.request.urlopen(
        urllib.request.Request(url, data, headers, method=method), timeout=30
    ) as response:
        return json.load(response)


def threshold(env, name, default):
    value = env.get(name, "").strip()
    try:
        return int(value) if value else default
    except ValueError:
        sys.exit(f"{name} must be a whole number, got {value!r}")


def required(env, name):
    value = env.get(name, "").strip()
    if not value:
        sys.exit(f"{name} is empty in .env")
    return value


def with_webhook(settings, webhook):
    webhooks = [
        hook
        for hook in settings.get("webhooks") or []
        if not hook.startswith(REPLACED_PREFIXES)
    ]
    return {**settings, "webhooks": [*webhooks, webhook]}


def apply_alerts(hub_url, env):
    webhook = f"discord://{required(env, 'DISCORD_ALERTS_WEBHOOK_TOKEN')}@{required(env, 'DISCORD_ALERTS_WEBHOOK_ID')}"
    disk = threshold(env, "BESZEL_DISK_ALERT_PERCENT", 85)
    temperature = threshold(env, "BESZEL_TEMPERATURE_ALERT_CELSIUS", 80)
    memory = threshold(env, "BESZEL_MEMORY_ALERT_PERCENT", 90)
    api = hub_url.rstrip("/") + "/api"

    try:
        auth = request(
            "POST",
            f"{api}/collections/users/auth-with-password",
            {
                "identity": env.get("BESZEL_EMAIL", ""),
                "password": env.get("BESZEL_PASSWORD", ""),
            },
        )
    except urllib.error.HTTPError as error:
        error.close()
        sys.exit("Beszel refuses BESZEL_EMAIL and BESZEL_PASSWORD of .env")
    token, user = auth["token"], auth["record"]["id"]

    query = urllib.parse.urlencode({"filter": f"user='{user}'"})
    existing = request(
        "GET", f"{api}/collections/user_settings/records?{query}", token=token
    )["items"]
    if existing:
        record = existing[0]
    else:
        record = request(
            "POST", f"{api}/collections/user_settings/records", {"user": user}, token
        )
    request(
        "PATCH",
        f"{api}/collections/user_settings/records/{record['id']}",
        {"settings": with_webhook(record.get("settings") or {}, webhook)},
        token,
    )

    systems = [
        system["id"]
        for system in request(
            "GET", f"{api}/collections/systems/records?perPage=500", token=token
        )["items"]
    ]
    if not systems:
        sys.exit("Beszel has no system yet, check that beszel-agent runs")
    for name, value in (
        ("Disk", disk),
        ("Temperature", temperature),
        ("Memory", memory),
        ("Status", 0),
    ):
        request(
            "POST",
            f"{api}/beszel/user-alerts",
            {
                "name": name,
                "value": value,
                "min": ALERT_MINUTES,
                "systems": systems,
                "overwrite": True,
            },
            token,
        )
    print(
        f"Beszel alerts on {len(systems)} system(s): disk over {disk}%, temperature over {temperature}°C, "
        f"memory over {memory}%, agent not answering, sent to Discord"
    )


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("Usage: beszel_alerts.py <hub url>")
    apply_alerts(sys.argv[1], os.environ)
