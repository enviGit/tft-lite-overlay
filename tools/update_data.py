#!/usr/bin/env python3
"""Refresh names in data/set19.json (stdlib only). Comps and tempo are preserved.

Names come from Riot Data Dragon. It lacks champion traits and a few augments,
and tier list sites use some other ids, so TFTAcademy and MetaTFT fill the gaps.
CommunityDragon has the Polish names and icons of augments missing there.
Usage: python tools/update_data.py [--version 16.24.1]
"""
import argparse
import datetime
import json
import pathlib
import re
import urllib.request

BASE = "https://ddragon.leagueoflegends.com"
ACADEMY = "https://tftacademy.com/api/assets"
METATFT_TIERS = "https://api-hc.metatft.com/tft-stat-api/augments_tiers"
METATFT_NAMES = "https://data.metatft.com/lookups/TFTSet19_latest_{}.json"
TABLES = "https://data.metatft.com/lookups/latest_TFTSet19_tables.json"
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


def fill_gaps(augments, official):
    """Polish names and icon addresses of augments that Data Dragon lacks."""
    files = {
        locale: {i["apiName"]: i for i in get(f"{GAME_FILES}/cdragon/tft/{locale}.json")["items"]}
        for locale in ("en_us", "pl_pl")
    }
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


# Loot that is a kind of thing rather than one item.
KINDS = {
    "DA_GoldCoin": "gold",
    "DA_GoldCoinPayload": "gold",
    "DA_GoldCoin_SpawnNearSource": "gold",
    "DA_GoldTable": "gold",
    "DA_AnvilComponent": "component_anvil",
    "DA_AnvilCompletedItems": "item_anvil",
    "DA_AnvilArtifact": "artifact_anvil",
    "DA_CompletedItems": "item",
    "DA_Radiants": "radiant",
    "Component": "component",
    "Craftable": "item",
    "Emblem": "emblem",
    "Radiant": "radiant",
    "Artifact": "artifact",
    "SpatOrPan": "spatula_or_pan",
    "Tacticians": "tactician",
    "DA_OneShopRerollPayloadAbility": "reroll",
    "DA_Glitterbomb19_UpgradeAllToRadiant": "all_radiant",
}
COST_TABLES = {
    "DT_19_OneCostTable": 1,
    "DT_19_TwoCostTable": 2,
    "DT_19_ThreeCostTable": 3,
    "DT_19_FourCostTable": 4,
    "DT_19_FiveCostTable": 5,
}
# Orbs that hold everything listed, not one of it.
WHOLE = {"DA_Glitterbomb19_RadiantFinaleOrb"}
SAME_ITEM = {"DA_Consumable_TinyChampionDuplicator": "TFT_Consumable_ChampionDuplicator_I"}


class Loot:
    """Turns nested loot tables into plain lists of what drops."""

    def __init__(self, tables, champions, items):
        self.tables = tables["lootTables"]
        self.mechanics = tables["mechanics"]
        self.cost = {c["id"]: c["cost"] for c in champions}
        self.by_name = {c["name"]: c["id"] for c in champions}
        self.items = {i["id"] for i in items}

    def children(self, node):
        shared = self.tables["shared"].get(node["apiName"], [])
        shared = shared.get("contents", []) if isinstance(shared, dict) else shared
        return node.get("contents") or shared

    def champion(self, name):
        # Some tables write DA_Ahri19 for DA_19_Ahri.
        other = re.sub(r"^DA_(\w+?)19$", r"DA_19_\1", name)
        return next((i for i in (name, other) if i in self.cost), None)

    def drops(self, node, times=1):
        """Everything that this node gives, as a list of entries."""
        repeated = node.get("type") == "table" and node.get("strategy") == "All"
        count = times * ((None if repeated else node.get("pickCount")) or node.get("count") or 1)
        name = node["apiName"]
        tags = [t.split(".")[-1] for f in node.get("filters", []) for t in f.get("requiredTags", [])]
        costs = node.get("costs") or [c for f in node.get("filters", []) for c in f.get("costs", [])]
        if "FiveCosts" in name:
            costs = [5]
        if name in COST_TABLES:
            costs = [COST_TABLES[name]]
        if costs:
            return [{"kind": "champion", "cost": costs[0], "count": count}]
        for key in (*tags[:1], name):
            if key in KINDS:
                return [{"kind": KINDS[key], "count": count}]
        item = SAME_ITEM.get(name, name)
        if item in self.items:
            return [{"id": item, "count": count}]
        if self.champion(name):
            return [{"id": self.champion(name), "count": count}]
        inside = self.children(node)
        if not inside:
            raise ValueError(name)
        if node.get("strategy") == "All" or name in WHOLE or len(inside) == 1:
            return [drop for child in inside for drop in self.drops(child, count)]
        if all(self.champion(child["apiName"]) for child in inside):
            costs = {self.cost[self.champion(child["apiName"])] for child in inside}
            if len(costs) == 1:
                return [{"kind": "champion", "cost": costs.pop(), "count": count}]
        if len(inside) > 40:
            return [{"kind": "champion", "count": count}]
        raise ValueError(f"{name}: a choice inside a reward")

    def options(self, nodes):
        """Equally likely rewards; the same one twice counts double."""
        found = []
        for node in nodes:
            drops = self.drops(node)
            chance = node.get("chance") or 1 / len(nodes)
            known = next((o for o in found if o["loot"] == drops), None)
            if known:
                known["chance"] += chance
            else:
                found.append({"chance": chance, "loot": drops})
        return [{**o, "chance": round(o["chance"], 4)} for o in found]


def payouts(tables, champions, items):
    loot = Loot(tables, champions, items)
    result = []
    for key in ("trueDamage", "hyperpop", "eightBit"):
        steps = []
        for step in tables["mechanics"]["cashoutLadders"][key]["tiers"]:
            if "lootTable" not in step:
                continue
            table = loot.tables[step["lootCategory"]][step["lootTable"]]
            inside = loot.children(table)
            try:
                if key == "eightBit":
                    options = [{"chance": 1, "loot": [d for node in inside for d in loot.drops(node)]}]
                else:
                    # A single entry may hold the real choice, one or two levels
                    # down, like "one random emblem".
                    while len(inside) == 1 and loot.children(inside[0]):
                        choices = loot.children(inside[0])
                        if inside[0].get("strategy") == "All" and len(choices) > 1:
                            break
                        kinds = {loot.cost.get(loot.champion(c["apiName"])) for c in choices}
                        if inside[0]["apiName"] in WHOLE or len(choices) > 40 or kinds in ({4}, {5}):
                            break
                        inside = choices
                    options = loot.options(inside)
            except ValueError as error:
                print("left out:", key, step["from"], error)
                continue
            steps.append({"from": step["from"], "options": options})
        result.append({"key": key, "steps": steps})
    gifts = loot.tables["seraphineGifts"]
    names = ("FirstReward", "SecondReward_ForReal")
    result.append({"key": "seraphine", "steps": [
        {"from": start, "options": [{"chance": 1, "loot": [
            d for node in loot.children(gifts[f"DT_Seraphine19_SpecialLootTable_{name}"]) for d in loot.drops(node)
        ]}]}
        for start, name in zip((1, 4), names)
    ]})
    result.append({"key": "twistedFate", "steps": hands(loot)})
    return result


def together(drops):
    """Two coins in a row become 2 gold."""
    found = []
    for drop in drops:
        what = {k: v for k, v in drop.items() if k != "count"}
        same = next((f for f in found if {k: v for k, v in f.items() if k != "count"} == what), None)
        if same:
            same["count"] += drop["count"]
        else:
            found.append(dict(drop))
    return found


def rewards(loot):
    """What orbs and augments give. Apart from the payouts, because versions
    before 0.3.4 would squeeze them all into one row."""
    tables = loot.tables
    whole = lambda table: [d for node in loot.children(table) for d in loot.drops(node)]
    step = lambda place, hand, options: {"from": place, "hand": hand, "options": options}
    sure = lambda table: [{"chance": 1, "loot": whole(table)}]
    best_first = lambda options: sorted(options, key=lambda o: -o["chance"])

    egg = loot.mechanics["goldenEgg"]
    eggs = [{"chance": o["chance"], "loot": whole(o)} for o in egg["outcomes"].values()]
    # The game does not say how likely each of these is.
    chaos = [{"chance": 0, "loot": whole(tables["callToChaos"][f"DT_CallToChaosLoot{x}"])} for x in "ABCDE"]
    orbs = ("SilverOrb_Stage12", "SilverOrb_Stage3+", "BlueOrb_Stage123", "BlueOrb_Stage4+", "GoldOrb_Stage23", "GoldOrb_Stage4+")
    result = [
        {"key": "orbs", "steps": [
            step(place, name, best_first(loot.options(loot.children(tables["orbs"][f"DA_{name}"]))))
            for place, name in enumerate(orbs, 1)
        ]},
        {"key": "goldenEgg", "steps": [step(egg["hatchRounds"], "egg", best_first(eggs))]},
        {"key": "augments", "steps": [
            step(1, "chaos", chaos),
            step(2, "expedition", sure(tables["expedition"]["DT_Expedition"])),
            step(3, "warpath", sure(tables["warpath"]["DT_Warpath_FinalLoot"])),
        ]},
    ]
    for option in (o for r in result for s in r["steps"] for o in s["options"]):
        option["loot"] = together(option["loot"])
    return result


def hands(loot):
    """What Twisted Fate pays for the champions in the shop. The app words the
    conditions; the best hand goes last, as in the other payouts."""
    tables = loot.tables["twistedFate"]
    sure = lambda drops: [{"chance": 1, "loot": drops}]
    rolled = lambda name: loot.options(loot.children(tables[f"DT_TwistedFate19_{name}"]))
    special = lambda name: sure([
        drop
        for node in loot.children(tables[f"DA_TwistedFate19_HandLoot_{name}"])
        for drop in loot.drops(node)
    ])
    steps = [
        ("pair", sure([{"kind": "gold", "count": 1}])),
        ("three", rolled("3OfAKindLoot")),
        ("four", rolled("4OfAKindLoot")),
        ("five", rolled("5OfAKindLoot")),
        ("five_again", rolled("5OfAKindRepeatLoot")),
        ("fire", special("FireStarted")),
        ("royal", special("RoyalFlush")),
        ("sevens", special("Lucky7s")),
        ("jhins", special("Four")),
        ("graves", special("Heart")),
    ]
    return [
        {"from": place, "hand": hand, "options": options}
        for place, (hand, options) in enumerate(steps, 1)
    ]


def unlock_needs(text, traits):
    """The condition in a form the app can check after a scan, if it can."""
    known = {t["name"] for t in traits}
    found = re.match(r"(\d+) unique (.+?)(?: or (.+?))? champions", text)
    if found:
        names = [name for name in found.groups()[1:] if name]
        # "6 unique star levels of ..." is something else.
        if set(names) <= known:
            return {"champions": {"count": int(found[1]), "traits": names}}
    found = re.match(r"Have (\d+) or more gold", text)
    return {"gold": int(found[1])} if found else None


def add_unlocks(champions, traits, english, polish):
    """What has to be done before a champion shows up in the shop."""
    local = {u["apiName"]: u for u in polish["units"]}
    clean = lambda text: re.sub(r"\s+", " ", re.sub(r"<[^>]*>|\(\s*\)", "", text or "")).replace(" )", ")").strip()
    unlocks = {u["apiName"]: u["unlock"] for u in english["units"] if u.get("unlock")}
    for champion in champions:
        unlock = unlocks.get(champion["id"])
        if not unlock:
            continue
        other = local.get(champion["id"], {}).get("unlock", {})
        champion["unlock"] = {
            "text": clean(unlock["manual_conditions"]),
            "text_pl": " / ".join(clean(c.get("text")) for c in other.get("conditions", [])) or None,
        }
        if unlock.get("levelRequired"):
            champion["unlock"]["level"] = unlock["levelRequired"]
        needs = unlock_needs(champion["unlock"]["text"], traits)
        if needs:
            champion["unlock"]["needs"] = needs


def shop_tables(data):
    """Odds per level, copies and champions per cost, and XP to the next level."""

    def at(steps, level):
        # A value holds until the next level that is listed.
        return [value for start, value in steps if start <= level][-1]

    costs = ["OneCostOdds", "TwoCostOdds", "ThreeCostOdds", "FourCostOdds", "FiveCostOdds"]
    # Level 11 takes a scroll of the Gu Feng trait; no XP leads there.
    odds = [[at(data["shopOdds"][cost], level) for cost in costs] for level in range(1, 12)]
    assert all(abs(sum(row) - 1) < 0.001 for row in odds), odds
    pool = data["shopPool"]
    return {
        "odds": odds,
        "copies": [pool["copiesByCost"][str(cost)] for cost in range(1, 6)],
        "champions": [pool["unitsByCost"][str(cost)] for cost in range(1, 6)],
        "xp": [at(data["expPerLevel"]["ExpBreakpoints"], level) for level in range(1, 10)],
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--version")
    version = parser.parse_args().version or get(f"{BASE}/api/versions.json")[0]
    data = json.loads(FILE.read_text(encoding="utf-8"))

    augments = merged(version, "tft-augments")
    official = {a["id"] for a in augments}
    extra = {a["apiName"]: a["name"] for a in get(f"{ACADEMY}/augments")["augments"]}
    metatft = get(METATFT_NAMES.format("en_us"))
    lookup = {a["apiName"]: a["name"] for a in metatft["augments"]}
    for tier in get(METATFT_TIERS)["content"]["content"]["tierList"]:
        for entry in tier["content"]:
            extra.setdefault(entry["id"], lookup.get(entry["id"]))
    add_other_ids(augments, extra)
    fill_gaps(augments, official)
    rarity = {a["apiName"]: a.get("rarity") for a in metatft["augments"]}
    for augment in augments:
        found = next((rarity[i] for i in [augment["id"], *augment.get("aliases", [])] if rarity.get(i)), None)
        if found:
            augment["rarity"] = found
    encounters = [
        {"id": e["apiName"], "name": e["name"], "about": re.sub(r"<[^>]*>-?", "", e["desc"]).replace("On Stage ,", "Later").strip()}
        for e in sorted(metatft["encounters"], key=lambda e: e["name"])
    ]
    for encounter in encounters:
        if encounter["id"] in FAVOURS:
            encounter["favours"] = FAVOURS[encounter["id"]]

    traits = merged(version, "tft-trait")
    trait_names = {t["id"]: t["name"] for t in traits}
    steps = {t["apiName"]: [e["minUnits"] for e in t["effects"]] for t in metatft["traits"]}
    for trait in traits:
        if trait["name"] in VARIES:
            trait["varies"] = True
        if trait["name"] in UPGRADES:
            trait["upgrade_of"] = UPGRADES[trait["name"]]
        elif trait["name"] not in UNCOUNTED:
            trait["thresholds"] = sorted(set(steps.get(trait["id"], [])))
    champion_traits = {
        c["apiName"]: sorted(trait_names[t] for t in c["traitContributions"] or [] if t in trait_names)
        for c in get(f"{ACADEMY}/champions")["champions"]
    }
    champions = merged(version, "tft-champion")
    for champion in champions:
        champion["traits"] = champion_traits.get(champion["id"], [])

    recipes = {i["apiName"]: i["composition"] for i in metatft["items"] if i.get("composition")}
    items = merged(version, "tft-item")
    for item in items:
        if len(recipes.get(item["id"], [])) == 2:
            item["recipe"] = recipes[item["id"]]
    tables = get(TABLES)
    shop, paid = shop_tables(tables), payouts(tables, champions, items)
    gifts = rewards(Loot(tables, champions, items))
    add_unlocks(champions, traits, metatft, get(METATFT_NAMES.format("pl_pl")))
    fresh = {"augments": augments, "champions": champions, "traits": traits, "items": items, "encounters": encounters}
    # A site that answers with half of its data must not empty the file.
    for kind, rows in fresh.items():
        before = len(data.get(kind, []))
        if len(rows) < 0.8 * before:
            raise SystemExit(f"only {len(rows)} {kind}, there were {before}")
    if data["data_version"] == version and data.get("shop") == shop and data.get("payouts") == paid and data.get("rewards") == gifts and all(data.get(k) == rows for k, rows in fresh.items()):
        print(f"{version}: nothing new")
        return
    # With the time, so that a second change on one day also counts as newer.
    updated = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%MZ")
    data.update(updated=updated, data_version=version, shop=shop, payouts=paid, rewards=gifts, **fresh)
    FILE.write_text(
        json.dumps(data, ensure_ascii=False, indent=1) + "\n", encoding="utf-8", newline="\n"
    )
    print(
        f"{version}: {len(augments)} augments, {len(items)} items, champions without traits:",
        [c["id"] for c in champions if not c["traits"]],
    )


if __name__ == "__main__":
    main()
