#!/usr/bin/env python3
"""Refresh names in data/set19.json from Riot Data Dragon (stdlib only).

Hand-edited parts (ratings, sources, comps, tempo) are preserved.
Usage: python tools/update_data.py [--version 16.24.1]
"""
import argparse
import json
import pathlib
import urllib.request

BASE = "https://ddragon.leagueoflegends.com"
FILE = pathlib.Path(__file__).resolve().parent.parent / "data" / "set19.json"


def get(url):
    request = urllib.request.Request(url, headers={"User-Agent": "data-updater"})
    with urllib.request.urlopen(request, timeout=30) as response:
        return json.load(response)


def names(version, locale, kind):
    data = get(f"{BASE}/cdn/{version}/data/{locale}/{kind}.json")["data"]
    return {key: value for key, value in data.items()}


def merged(version, kind):
    english, polish = names(version, "en_US", kind), names(version, "pl_PL", kind)
    rows = []
    for key, value in sorted(english.items(), key=lambda kv: (kv[1]["name"], kv[0])):
        row = {"id": key, "name": value["name"]}
        local = polish.get(key, {}).get("name", value["name"])
        if local != value["name"]:
            row["name_pl"] = local
        if "cost" in value:
            row["cost"] = value["cost"]
        rows.append(row)
    return rows


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--version")
    version = parser.parse_args().version or get(f"{BASE}/api/versions.json")[0]
    data = json.loads(FILE.read_text(encoding="utf-8"))
    ratings = {a["id"]: {m: a[m] for m in ("ranked", "double_up") if m in a} for a in data["augments"]}
    augments = merged(version, "tft-augments")
    for augment in augments:
        augment.update(ratings.get(augment["id"], {}))
    lost = [k for k, v in ratings.items() if v and k not in {a["id"] for a in augments}]
    data.update(
        data_version=version,
        augments=augments,
        champions=merged(version, "tft-champion"),
        traits=merged(version, "tft-trait"),
    )
    lines = json.dumps(data, ensure_ascii=False, indent=1)
    FILE.write_text(lines + "\n", encoding="utf-8", newline="\n")
    print(f"{version}: {len(augments)} augments, rated augments no longer present: {lost}")


if __name__ == "__main__":
    main()
