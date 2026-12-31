#!/usr/bin/env python3
"""Refresh names in data/set19.json (stdlib only). Comps and tempo are preserved.

Names come from Riot Data Dragon. CommunityDragon, which holds the files of the
game, has what is missing there: rarity, trait steps, recipes, some Polish names
and icons. TFTAcademy lists traits of champions, encounters, shop odds and
payouts, and the League of Legends Wiki (CC BY-SA 3.0) how champions are unlocked.
Usage: python tools/update_data.py [--version 16.24.1]
"""
import argparse
import datetime
import functools
import html
import json
import pathlib
import re
import urllib.request

BASE = "https://ddragon.leagueoflegends.com"
ACADEMY = "https://tftacademy.com/api/assets"
WIKI_UNLOCKS = "https://wiki.leagueoflegends.com/en-us/TFT:Unlockables"
GAME_FILES = "https://raw.communitydragon.org/latest"
# The panel counts stars here, or the step is not a number of champions.
UNCOUNTED = {"K/DA", "Beach Pop", "Mystical Instrument"}
# Given to different champions during a game.
VARIES = {"Collab", "Mystical Instrument"}
# Seraphine's trait changes its name as she upgrades.
UPGRADES = {"Rising Star": "Indie", "Superstar": "Indie"}
# What an opening encounter favours. Nobody publishes results per encounter, so
# this follows from what each one gives. Those left out change little.
FAVOURS = {
    "DA_19_GoldenGala": "gold_augments",
    "DA_19_PrismaticParty": "prismatic_augments",
    "DA_19_PrismaticTour": "prismatic_augments",
    "DA_19_2CostStart": "reroll2",
    "DA_19_3CostStart": "reroll3",
    "DA_19_UpgradedStart": "reroll1",
    "DA_19_SuperstarEncounter": "reroll1",
    "DA_19_RerollSubscription": "reroll",
    "DA_19_CheaperLevels": "levels",
    "DA_19_5CostEncounter": "levels",
    "DA_19_GoldSubscription": "levels",
    "DA_19_ScuttleParty": "levels",
    "DA_19_EmblemEnsemble": "emblems",
    "DA_19_AnvilComponents": "items",
    "DA_19_Encounter_CompletedAnvil": "items",
    "DA_19_ItemForge": "items",
    "DA_19_RadiantItemEncounter": "items",
    "DA_19_SalvagerEncounter": "items",
}
FILE = pathlib.Path(__file__).resolve().parent.parent / "data" / "set19.json"


def download(url):
    request = urllib.request.Request(url, headers={"User-Agent": "data-updater"})
    with urllib.request.urlopen(request, timeout=30) as response:
        return response.read().decode("utf-8")


def get(url):
    return json.loads(download(url))


def table(name, set_number):
    return get(f"https://tftacademy.com/api/tables/{name}?set={set_number}")["data"]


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


def plus_count(augment_id):
    count = 0
    while augment_id.endswith("Plus"):
        augment_id, count = augment_id[:-4], count + 1
    return count


def add_other_ids(augments, extra):
    """Attach foreign ids as aliases of same-named augments, or add new ones."""
    known = {a["id"] for a in augments}
    for key, name in sorted(extra.items()):
        if key in known or not name or "_Level" in key:
            continue
        same = [a for a in augments if a["name"].lower() == name.lower()]
        same.sort(key=lambda a: plus_count(a["id"]) != plus_count(key))
        if same:
            same[0].setdefault("aliases", []).append(key)
        else:
            augments.append({"id": key, "name": name})
    augments.sort(key=lambda a: (a["name"], a["id"]))


def fill_gaps(augments, official, files):
    """Polish names and icon addresses of augments that Data Dragon lacks."""
    for augment in augments:
        if augment["id"] in official:
            continue
        # Some variants have no entry of their own, only the base augment has.
        base = re.sub(r"(Silver|Gold|Prismatic|Plus)$", "", augment["id"])
        key = next((k for k in (augment["id"], base) if k in files["en_us"]), None)
        if not key:
            print("no game data for", augment["id"])
            continue
        english, polish = files["en_us"][key], files["pl_pl"].get(key, {})
        name = polish.get("name")
        if key != augment["id"] and name:
            # The same text with another number, such as "Gain 28 Gold".
            for old, new in zip(re.findall(r"\d+", english["name"]), re.findall(r"\d+", augment["name"])):
                name = name.replace(old, new)
        if name and name != augment["name"]:
            augment["name_pl"] = name
        augment["icon"] = f"{GAME_FILES}/game/" + re.sub(r"\.\w+$", ".png", english["icon"].lower())


def add_rarity(augments, files, academy, known):
    """From the game files, or from the tier list where they say nothing."""
    before = {a["id"]: a.get("rarity") for a in known}
    listed = {a["apiName"]: {1: "Silver", 2: "Gold", 3: "Prismatic"}.get(a["tier"]) for a in academy}
    for augment in augments:
        ids = [augment["id"], *augment.get("aliases", [])]
        in_game = [files["en_us"].get(i, {}).get("tier") for i in ids]
        found = next((r for r in [*in_game, *map(listed.get, ids), before.get(augment["id"])] if r), None)
        if found:
            augment["rarity"] = found


# Loot that is a kind of thing rather than one item.
KINDS = {
    "DA_AnvilComponent": "component_anvil",
    "DA_AnvilCompletedItems": "item_anvil",
    "DA_AnvilArtifact": "artifact_anvil",
    "DA_Glitterbomb19_UpgradeAllToRadiant": "all_radiant",
    "Component": "component",
    "Craftable": "item",
    "Emblem": "emblem",
    "Radiant": "radiant",
    "Artifact": "artifact",
    "Tacticians": "tactician",
}


class Loot:
    """Turns rewards of the TFTAcademy tables into drops of the data file."""

    def __init__(self, champions, items):
        self.champions = {c["id"]: c for c in champions}
        self.items = {i["id"] for i in items}
        self.ids = {thing["name"]: thing["id"] for thing in [*champions, *items]}

    def drop(self, reward):
        kind, asset, count = reward["kind"], reward.get("asset"), reward["count"]
        if kind in ("gold", "reroll", "xp"):
            return {"kind": kind, "count": count}
        if kind == "random_champion":
            return {"kind": "champion", "cost": reward["costs"][0], "count": count}
        if kind == "random_item":
            kind = KINDS[reward["requiredTags"][0].split(".")[-1]]
            return {"kind": kind, "count": count}
        if asset in KINDS:
            return {"kind": KINDS[asset], "count": count}
        if asset in self.items or asset in self.champions:
            return {"id": asset, "count": count}
        if kind == "choice":
            # Several of a long list of champions, which all cost the same.
            first = reward["label"].split(": ")[1].split(" | ")[0]
            return {"kind": "champion", "cost": self.champions[self.ids[first]]["cost"], "count": count}
        # Something with a name of its own, such as another augment.
        return {"kind": reward["label"], "count": count}

    def one_of(self, reward):
        """The things that a random reward names, if there are only a few."""
        label = reward["label"]
        if label.startswith("one of: "):
            named = [re.fullmatch(r"(\d+)x (.+)", part).groups() for part in label[8:].split(" | ")]
            return [{"id": self.ids[name], "count": int(count)} for count, name in named]
        emblems = re.fullmatch(r"random emblem \((.+)\)", label)
        if emblems:
            return [{"id": self.ids[f"{name} Emblem"], "count": 1} for name in emblems[1].split(", ")]
        return None

    def options(self, outcomes):
        """Equally likely rewards; the same one twice counts double."""
        found = []
        for outcome in outcomes:
            # The game does not say how likely some of them are.
            chance = 0 if outcome.get("chanceAssumed") else outcome["chance"] / 100
            named = self.one_of(outcome["rewards"][0]) if len(outcome["rewards"]) == 1 else None
            choices = [[drop] for drop in named or []] or [[self.drop(r) for r in outcome["rewards"]]]
            for drops in choices:
                known = next((o for o in found if o["loot"] == drops), None)
                if known:
                    known["chance"] += chance / len(choices)
                else:
                    found.append({"chance": chance / len(choices), "loot": drops})
        found = [{**o, "chance": round(o["chance"], 4)} for o in found]
        return sorted(found, key=lambda o: -o["chance"])


def drops(*things):
    """Written short: a kind or an id, and how many; a number is a champion of that cost."""
    known = {"gold", "component", "component_anvil", "item_anvil"}
    return [
        {"kind": "champion", "cost": what, "count": count} if isinstance(what, int)
        else {"kind" if what in known else "id": what, "count": count}
        for what, count in things
    ]


def equal(*rewards):
    return [{"chance": round(1 / len(rewards), 4), "loot": drops(*reward)} for reward in rewards]


# What no table lists, from the wiki and Riot's notes to patches 19.1 and 19.2.
# To be checked by hand when a patch changes them.
PLAIN_HANDS = {
    "pair": equal([("gold", 1)]),
    "three": [
        {"chance": 0.75, "loot": drops((3, 1))},
        {"chance": 0.2, "loot": drops((4, 1))},
        {"chance": 0.05, "loot": drops((5, 1))},
    ],
    "four": equal([(4, 1), (3, 1)], [("gold", 6)], [("component", 1)]),
    "five": equal(
        [("item_anvil", 1), ("gold", 12)],
        [("component_anvil", 1), ("DA_TwistedFate19", 1), ("gold", 12)],
        [("DA_LuckyItemChest", 1), ("gold", 10)],
    ),
    "five_again": equal([(4, 1), (3, 1), (2, 1), (1, 1)], [("gold", 12)], [(5, 1), ("gold", 6)]),
}
SPECIAL_HANDS = {
    "fire": "fire started",
    "royal": "Royal Flush",
    "sevens": "Lucky 7s",
    "jhins": "FOUR!",
    "graves": "Partner in Crime",
}


def payouts(tables, loot, known):
    ladder = lambda name: [
        {"from": step["min"], "options": loot.options(step["outcomes"])} for step in tables(name)
    ]
    # The best hand goes last, as in the other payouts. The app words the conditions.
    named = {row["title"]: loot.options(row["outcomes"]) for row in tables("twisted-fate-hands")}
    hands = {**PLAIN_HANDS, **{hand: named[title] for hand, title in SPECIAL_HANDS.items()}}
    return replaced(known, {
        "trueDamage": ladder("true-damage-cashouts"),
        "hyperpop": ladder("hyperpop-rewards"),
        "eightBit": ladder("8-bit-cashouts"),
        "twistedFate": [
            {"from": place, "hand": hand, "options": options}
            for place, (hand, options) in enumerate(hands.items(), 1)
        ],
    })


def rewards(tables, loot, known):
    """What augments give that do not say it themselves."""
    last = lambda name: loot.options(tables(name)[-1]["outcomes"])
    step = lambda place, hand, options: {"from": place, "hand": hand, "options": options}
    return replaced(known, {
        "goldenEgg": [step(11, "egg", last("the-golden-egg"))],
        "augments": [
            step(1, "chaos", last("call-to-chaos")),
            step(2, "expedition", last("expedition")),
            step(3, "warpath", last("warpath")),
        ],
    })


def replaced(known, fresh):
    """Those that no table lists, loot orbs and the gifts of Seraphine, stay as
    they are in the file. To be checked by hand when a patch changes them."""
    return [{"key": p["key"], "steps": fresh.get(p["key"], p["steps"])} for p in known]


def encounters(rows, known):
    """What a game can open with. Ids stay, because the app remembers them."""
    ids = {e["name"]: e["id"] for e in known}
    result = []
    for row in sorted(rows, key=lambda row: row["name"]):
        name = row["name"]
        entry = {"id": ids.get(name) or "DA_19_" + re.sub(r"\W", "", name), "name": name, "about": row["effect"]}
        if entry["id"] in FAVOURS:
            entry["favours"] = FAVOURS[entry["id"]]
        result.append(entry)
    return result


def unlock_needs(text, traits):
    """The condition in a form the app can check after a scan, if it can."""
    known = {t["name"] for t in traits}
    found = re.match(r"(\d+) unique (.+?)(?: or (.+?))? champions", text)
    if found:
        names = [name for name in found.groups()[1:] if name]
        # "6 unique star levels of ..." is something else.
        if set(names) <= known:
            return {"champions": {"count": int(found[1]), "traits": names}}
    found = re.match(r"Have (\d+) gold or more", text)
    return {"gold": int(found[1])} if found else None


# The conditions in Polish. One that changes shows up in English until it is
# translated here again.
UNLOCKS_PL = {
    "2-Star Ziggs with 1 item.": "Ziggs na 2* z 1 itemem.",
    "A Beach Pop champion with 2 items.": "Postać z cechą Plażowy Pop z 2 itemami.",
    "Have your Hyperpop champions cast 10 times with the trait active.": "Postacie z cechą Hiperpop rzucają umiejętności 10 razy, gdy cecha jest aktywna.",
    "A Classical, Renegade, or Trickshot champion with 2 items.": "Postać z cechą Klasyczny, Renegat lub Giwera z 2 itemami.",
    "Reroll 4 times before Stage 2 Carousel.": "4 rerolle przed karuzelą w etapie 2.",
    "Get 5 kills with Hyperpop active.": "5 zabójstw z aktywną cechą Hiperpop.",
    "3 unique K/DA or Renegade champions.": "3 różne postacie z cechą K/DA lub Renegat.",
    "2-star Annie holding 1 item.": "Annie na 2* z 1 itemem.",
    "A Chain Vest equipped to a Caster or Marksman.": "Kamizelka Kolcza na postaci z rolą Caster lub Marksman.",
    "4 unique Heartsteel or Prodigy champions.": "4 różne postacie z cechą Heartsteel lub Geniusz.",
    "An Ionic Spark or Hitmaker champion with 3 items.": "Postać z cechą Ionic Spark lub Hitmaker z 3 itemami.",
    "4 unique Pentakill or Swiftstriker champions.": "4 różne postacie z cechą Pentakill lub Napastnik.",
    "Enemies spend 275 seconds Captivated by Classical.": "Przeciwnicy są zauroczeni przez cechę Klasyczny łącznie przez 275 sekund.",
    "5 unique star levels of Rock or Trickshot.": "5 różnych poziomów gwiazdek postaci z cechą Rock lub Giwera.",
    "Allies deal 25000 damage while fielding Xayah.": "Drużyna zadaje 25000 obrażeń, gdy Xayah jest na planszy.",
    "6 unique star levels of True Damage or Slayer champions.": "6 różnych poziomów gwiazdek postaci z cechą True Damage lub Pogromca.",
    "5 unique Beach Pop or Juggernaut champions.": "5 różnych postaci z cechą Plażowy Pop lub Moloch.",
    "12 unique star levels of K/DA without True Damage Akali unlocked.": "12 różnych poziomów gwiazdek postaci K/DA, o ile Akali z True Damage nie jest odblokowana.",
    "Earn 320 True Damage Bling without K/DA Akali unlocked.": "320 Blingu z True Damage, o ile Akali z K/DA nie jest odblokowana.",
    "2-star Alune or Yone.": "Alune lub Yone na 2*.",
    "Ionic Spark fans cheer 250 times.": "Fani Ionic Spark wiwatują 250 razy.",
    "Earn 25 interest while fielding Xayah.": "25 golda z odsetek, gdy Xayah jest na planszy.",
    "Deal 40 player damage while fielding Xayah.": "40 obrażeń zadanych graczom, gdy Xayah jest na planszy.",
    "9 unique star levels of Pentakill.": "9 różnych poziomów gwiazdek postaci z cechą Pentakill.",
    "Have 85 gold or more at the end of combat.": "Co najmniej 85 golda na koniec walki.",
    "A champion of each cost starts in a Beach Pop hex.": "Postać każdego kosztu zaczyna walkę na polu Plażowego Popu.",
    "Collect 900 Hyperpop Hype.": "900 punktów Hype z cechy Hiperpop.",
    "Only 1 champion in the 2 front rows of the battlefield.": "Tylko 1 postać w dwóch przednich rzędach.",
    "Collect all 5 members of Baron's ensemble. / Deal 60000 damage with your strongest Malzahar.": "Zbierz cały 5-osobowy zespół Barona. / 60000 obrażeń najsilniejszego Malzahara.",
    "Win 4 combats in a row at Level 8+ / Lose 3 combats in a row at Level 8+": "4 wygrane walki z rzędu na poziomie 8+ / 3 przegrane walki z rzędu na poziomie 8+",
    "9 or more non-unique traits.": "Co najmniej 9 aktywnych cech, nie licząc unikalnych.",
    "Collab champions are inspired 20 times during player combat.": "Postacie z cechą Współpraca dostają inspirację 20 razy w walkach z graczami.",
}


def add_unlocks(champions, traits, page):
    """What has to be done before a champion shows up in the shop."""
    known = {t["name"].lower(): t["name"] for t in traits}

    def plain(cell):
        # The amount of gold stands next to a picture of a coin.
        cell = re.sub(r'<img alt="An icon representing Gold".*?</span>\s*</span>\s*<span[^>]*>(\d+)</span>', r"\1 gold", cell, flags=re.S)
        cell = re.sub(r"<br ?/?>", " / ", cell)
        text = re.sub(r"\s+", " ", html.unescape(re.sub(r"<[^>]*>", "", cell))).strip()
        # Names of traits as everywhere else: HEARTSTEEL is Heartsteel.
        return re.sub(r"\b[A-Z]{6,}\b", lambda m: known.get(m[0].lower(), m[0]), text)

    # Tocker's Trials have conditions of their own further down.
    usual = page.split('id="In_Tocker')[0]
    for row in re.findall(r"<tr>(.*?)</tr>", usual, re.S):
        cells = re.findall(r"<td[^>]*>(.*?)</td>", row, re.S)
        if len(cells) != 3 or 'data-set="19"' not in cells[0]:
            continue
        # Two champions with one name differ by the trait: Akali (K/DA).
        name, trait = re.fullmatch(r"(.+?)(?: \((.+)\))?", plain(cells[0])).groups()
        champion = next(
            (c for c in champions if c["name"] == name and (not trait or trait in c["traits"])), None
        )
        if not champion:
            print("no champion for the unlock of", name, trait)
            continue
        level, text = re.fullmatch(r"(?:Field in combat: )?(?:Level (\d+) \+ )?(.+)", plain(cells[2])).groups()
        unlock = champion["unlock"] = {"text": text, "text_pl": UNLOCKS_PL.get(text)}
        if not unlock["text_pl"]:
            print("not translated:", name, "|", text)
        if level:
            unlock["level"] = int(level)
        needs = unlock_needs(text, traits)
        if needs:
            unlock["needs"] = needs


def shop_tables(tables):
    """Odds per level, copies and champions per cost, and XP to the next level."""
    # Level 11 takes a scroll of the Gu Feng trait; no XP leads there.
    odds = [[row["odds"][str(cost)] / 100 for cost in range(1, 6)] for row in tables("shop-odds")]
    assert len(odds) == 11 and all(abs(sum(row) - 1) < 0.001 for row in odds), odds
    pool = tables("champion-pool-size")[:5]
    return {
        "odds": odds,
        "copies": [row["copies"] for row in pool],
        "champions": [row["champions"] for row in pool],
        "xp": [row["xpToNext"] for row in tables("experience")[:9]],
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--version")
    version = parser.parse_args().version or get(f"{BASE}/api/versions.json")[0]
    data = json.loads(FILE.read_text(encoding="utf-8"))

    tables = functools.cache(lambda name: table(name, data["set"]))
    game = {locale: get(f"{GAME_FILES}/cdragon/tft/{locale}.json") for locale in ("en_us", "pl_pl")}
    files = {locale: {i["apiName"]: i for i in content["items"]} for locale, content in game.items()}

    augments = merged(version, "tft-augments")
    official = {a["id"] for a in augments}
    academy = get(f"{ACADEMY}/augments")["augments"]
    # One that is not listed any more stays, in case it is still offered.
    listed = {a["id"]: a["name"] for a in data["augments"] if a["id"] in files["en_us"]}
    add_other_ids(augments, listed | {a["apiName"]: a["name"] for a in academy})
    fill_gaps(augments, official, files)
    add_rarity(augments, files, academy, data["augments"])

    traits = merged(version, "tft-trait")
    trait_names = {t["id"]: t["name"] for t in traits}
    in_game = game["en_us"]["sets"][str(data["set"])]["traits"]
    steps = {t["apiName"]: [e["minUnits"] for e in t["effects"]] for t in in_game}
    for trait in traits:
        if trait["name"] in VARIES:
            trait["varies"] = True
        if trait["name"] in UPGRADES:
            trait["upgrade_of"] = UPGRADES[trait["name"]]
        elif trait["name"] not in UNCOUNTED:
            trait["thresholds"] = sorted(set(steps.get(trait["id"], [])))
    described = get(f"{ACADEMY}/champions")["champions"]
    champion_traits = {
        c["apiName"]: sorted(trait_names[t] for t in c["traitContributions"] or [] if t in trait_names)
        for c in described
    }
    champions = merged(version, "tft-champion")
    for champion in champions:
        champion["traits"] = champion_traits.get(champion["id"], [])

    items = merged(version, "tft-item")
    for item in items:
        recipe = files["en_us"].get(item["id"], {}).get("composition") or []
        if len(recipe) == 2:
            item["recipe"] = recipe
    item_names = {i["id"]: i["name"] for i in items}
    wanted = {c["apiName"]: c["recommendedItems"] or [] for c in described}
    for champion in champions:
        found = [item_names[i] for i in wanted.get(champion["id"], []) if i in item_names]
        champion["good_items"] = list(dict.fromkeys(found))
    # A new set can be out before its numbers are; then the known ones stay.
    known = {c["id"]: c["planner"] for c in data["champions"] if "planner" in c}
    listed = get(f"{GAME_FILES}/cdragon/tft/teamplanner.json").get(f"TFTSet{data['set']}", [])
    numbers = known | {c["character_id"]: c["team_planner_code"] for c in listed}
    for champion in champions:
        if champion["id"] in numbers:
            champion["planner"] = numbers[champion["id"]]
    loot = Loot(champions, items)
    # Riot numbers the client apart from the set, and leaves out the hotfix letter.
    named = re.search(rf"Patch ({data['set']}\.\d+[a-z]?)\b", download("https://tftacademy.com/tierlist/comps"))
    patch = named[1] if named else data["patch"]
    shop = shop_tables(tables)
    paid, gifts = payouts(tables, loot, data["payouts"]), rewards(tables, loot, data["rewards"])
    add_unlocks(champions, traits, download(WIKI_UNLOCKS))
    before = [c["id"] for c in data["champions"] if c.get("unlock")]
    if sum("unlock" in c for c in champions) < 0.8 * len(before):
        raise SystemExit("the list of unlocks is incomplete")
    fresh = {
        "augments": augments,
        "champions": champions,
        "traits": traits,
        "items": items,
        "encounters": encounters(tables("encounter-odds"), data["encounters"]),
    }
    # A site that answers with half of its data must not empty the file.
    for kind, rows in fresh.items():
        before = len(data.get(kind, []))
        if len(rows) < 0.8 * before:
            raise SystemExit(f"only {len(rows)} {kind}, there were {before}")
    if data["data_version"] == version and data["patch"] == patch and data.get("shop") == shop and data.get("payouts") == paid and data.get("rewards") == gifts and all(data.get(k) == rows for k, rows in fresh.items()):
        print(f"{version}: nothing new")
        return
    # With the time, so that a second change on one day also counts as newer.
    updated = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%MZ")
    data.update(updated=updated, patch=patch, data_version=version, shop=shop, payouts=paid, rewards=gifts, **fresh)
    FILE.write_text(
        json.dumps(data, ensure_ascii=False, indent=1) + "\n", encoding="utf-8", newline="\n"
    )
    print(
        f"{version}: {len(augments)} augments, {len(items)} items, champions without traits:",
        [c["id"] for c in champions if not c["traits"]],
    )


if __name__ == "__main__":
    main()
