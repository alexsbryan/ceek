"""Synthetic evaluation of the City Hall nine-feed refresh workflow.

The fixture has nine dated feeds, two hotel groups' lobbying contacts, a
competing Chamber name, a bill and its agenda item, and an updated campaign
feed.  Independent join outputs are computed from the fixture here, outside
the scenario.  Expected counts and entity names live only in this verifier;
``cityhall.py`` contains no answer key.
"""

import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from collections import Counter, defaultdict
from pathlib import Path

from cityhall import CityhallError, run_case
from trials import TrialError, preflight, run as run_trial, verify as verify_trial

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "quality/rewrite/cityhall.py"
REVISION = "a" * 40

SNAPSHOT_DATE = "2026-11-14"
UPDATED_DATE = "2026-11-15"
AGENDA_DATE = "2026-11-17"
BILL = "B-17"
OTHER_BILL = "B-99"
HOTEL_ASSOC = "California Hotel & Lodging Association"
HOTEL_COUNCIL = "Hotel Council of San Francisco"
CHAMBER = "San Francisco Chamber of Commerce"
COMPETING_CHAMBER = "Chamber of Commerce"
HOTEL_ASSOC_CONTACTS = 29
HOTEL_COUNCIL_CONTACTS = 13
CANARY = "PRIVATE-CANARY-CITYHALL"

JOIN_SPECS = [
    {
        "name": "hotel-contacts-legislation",
        "left": "lobbying",
        "right": "legislation",
        "left_field": "bill",
        "right_field": "bill",
    },
    {
        "name": "hotel-contacts-agenda",
        "left": "lobbying",
        "right": "agenda",
        "left_field": "bill",
        "right_field": "bill",
    },
    {
        "name": "legislation-agenda",
        "left": "legislation",
        "right": "agenda",
        "left_field": "bill",
        "right_field": "bill",
    },
    {
        "name": "chamber-lobbying",
        "left": "organizations",
        "right": "lobbying",
        "left_field": "entity",
        "right_field": "client",
    },
    {
        "name": "chamber-campaign",
        "left": "organizations",
        "right": "campaign",
        "left_field": "entity",
        "right_field": "donor",
    },
]


def _binary():
    override = os.environ.get("CEEK_CITYHALL_BINARY")
    candidates = [Path(override)] if override else []
    candidates += [
        ROOT / "rewrite/target/release/ceek",
        ROOT / "rewrite/target/debug/ceek",
    ]
    for path in candidates:
        if path.is_file():
            return path
    subprocess.run(
        ["cargo", "build", "--locked", "-p", "ceek"],
        cwd=ROOT / "rewrite",
        check=True,
        stdout=subprocess.DEVNULL,
    )
    path = ROOT / "rewrite/target/debug/ceek"
    if not path.is_file():
        raise RuntimeError("locked rewrite build did not produce target/debug/ceek")
    return path


def _sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _write_json(path: Path, value) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2) + "\n",
        encoding="utf-8",
    )


def _write_jsonl(path: Path, records) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        "".join(
            json.dumps(record, ensure_ascii=False, sort_keys=True) + "\n"
            for record in records
        ),
        encoding="utf-8",
    )


def _record(identifier: str, feed: str, content: str, **metadata):
    record = {
        "id": identifier,
        "content": content,
        "url": f"https://example.test/cityhall/{feed}/{identifier}",
        "source_id": f"src-{identifier}",
        "date": SNAPSHOT_DATE,
    }
    record.update(metadata)
    return record


def _feed_records():
    lobbying = []
    for index in range(1, HOTEL_ASSOC_CONTACTS + 1):
        content = f"Synthetic hotel association lobbying contact {index}."
        if index == 1:
            content += f" {CANARY}"
        lobbying.append(
            _record(
                f"lobby-hotel-assoc-{index:03d}",
                "lobbying",
                content,
                bill=BILL,
                client=HOTEL_ASSOC,
            )
        )
    for index in range(1, HOTEL_COUNCIL_CONTACTS + 1):
        lobbying.append(
            _record(
                f"lobby-hotel-council-{index:03d}",
                "lobbying",
                f"Synthetic hotel council lobbying contact {index}.",
                bill=BILL,
                client=HOTEL_COUNCIL,
            )
        )
    lobbying.extend(
        [
            _record(
                "lobby-chamber-001",
                "lobbying",
                "Synthetic chamber lobbying contact one.",
                bill=OTHER_BILL,
                client=CHAMBER,
            ),
            _record(
                "lobby-chamber-002",
                "lobbying",
                "Synthetic chamber lobbying contact two.",
                bill=OTHER_BILL,
                client=CHAMBER,
            ),
            _record(
                "lobby-chamber-decoy-001",
                "lobbying",
                "Synthetic competing-name chamber contact.",
                bill=OTHER_BILL,
                client=COMPETING_CHAMBER,
            ),
        ]
    )
    return {
        "legislation": [
            _record(
                "leg-1",
                "legislation",
                "Bill B-17 sets hotel cleaning rules.",
                bill=BILL,
            ),
        ],
        "agenda": [
            _record(
                "agenda-1",
                "agenda",
                "Agenda for 17 November 2026 lists Bill B-17.",
                bill=BILL,
                date=AGENDA_DATE,
            ),
        ],
        "lobbying": lobbying,
        "campaign": [
            _record(
                "gift-chamber-001",
                "campaign",
                "Synthetic chamber campaign gift one.",
                donor=CHAMBER,
            ),
            _record(
                "gift-chamber-002",
                "campaign",
                "Synthetic chamber campaign gift two.",
                donor=CHAMBER,
            ),
            _record(
                "gift-chamber-decoy-001",
                "campaign",
                "Synthetic competing-name campaign gift.",
                donor=COMPETING_CHAMBER,
            ),
        ],
        "organizations": [
            _record(
                "org-hotel-assoc",
                "organizations",
                "Synthetic hotel association organization.",
                entity=HOTEL_ASSOC,
            ),
            _record(
                "org-hotel-council",
                "organizations",
                "Synthetic hotel council organization.",
                entity=HOTEL_COUNCIL,
            ),
            _record(
                "org-chamber",
                "organizations",
                "Synthetic chamber organization.",
                entity=CHAMBER,
            ),
            _record(
                "org-chamber-decoy",
                "organizations",
                "Synthetic competing-name chamber organization.",
                entity=COMPETING_CHAMBER,
            ),
        ],
        "planning": [
            _record("planning-1", "planning", "Synthetic planning application.")
        ],
        "minutes": [_record("minutes-1", "minutes", "Synthetic board minutes.")],
        "votes": [_record("votes-1", "votes", "Synthetic board vote.")],
        "contracts": [_record("contracts-1", "contracts", "Synthetic city contract.")],
    }


def _updated_records(feeds):
    updated = {
        name: [dict(record) for record in records]
        for name, records in feeds.items()
    }
    updated["campaign"].append(
        _record(
            "gift-chamber-003",
            "campaign",
            "Synthetic chamber campaign gift three.",
            donor=CHAMBER,
            date=UPDATED_DATE,
        )
    )
    return updated


def _expected_join(feeds, spec):
    left_docs = feeds[spec["left"]]
    right_docs = feeds[spec["right"]]
    left_field = spec["left_field"]
    right_field = spec["right_field"]
    left_values = {
        record[left_field] for record in left_docs if left_field in record
    }
    right_values = {
        record[right_field] for record in right_docs if right_field in record
    }
    edges = sorted(
        {
            (left["id"], right["id"])
            for left in left_docs
            for right in right_docs
            if left_field in left
            and right_field in right
            and left[left_field] == right[right_field]
        }
    )
    return {
        "left": spec["left"],
        "right": spec["right"],
        "left_field": left_field,
        "right_field": right_field,
        "left_missing": sum(
            1 for record in left_docs if left_field not in record
        ),
        "right_missing": sum(
            1 for record in right_docs if right_field not in record
        ),
        "left_unmatched": sum(
            1
            for record in left_docs
            if left_field in record and record[left_field] not in right_values
        ),
        "right_unmatched": sum(
            1
            for record in right_docs
            if right_field in record and record[right_field] not in left_values
        ),
        "total": len(edges),
        "edges": [
            {"left": left, "right": right} for left, right in edges
        ],
    }


def _independent_joins(feeds, updated_feeds):
    return {
        "date": SNAPSHOT_DATE,
        "joins": {
            spec["name"]: _expected_join(feeds, spec) for spec in JOIN_SPECS
        },
        "updated": {
            "date": UPDATED_DATE,
            "joins": {
                spec["name"]: _expected_join(updated_feeds, spec)
                for spec in JOIN_SPECS
            },
        },
    }


def _recipe(feed: str):
    return {
        "corpus": f"cityhall-synthetic-{feed}",
        "scope": f"Synthetic City Hall feed {feed}",
        "custody": "Personal",
        "split_headings": False,
        "ontology": {"fields": {"record.date": "One"}},
        "rules": [],
    }


def write_fixture(directory: Path) -> dict:
    directory.mkdir(parents=True, exist_ok=True)
    feeds = _feed_records()
    updated_feeds = _updated_records(feeds)
    sources = {}
    recipes = {}
    updates = {}
    for name in sorted(feeds):
        recipe_path = directory / f"{name}.recipe.json"
        source_path = directory / f"{name}.jsonl"
        _write_json(recipe_path, _recipe(name))
        _write_jsonl(source_path, feeds[name])
        recipes[name] = recipe_path
        sources[name] = source_path
    updated_campaign = directory / "campaign-updated.jsonl"
    _write_jsonl(updated_campaign, updated_feeds["campaign"])
    updates["campaign"] = updated_campaign

    contract = {
        "consumer": "synthetic-cityhall-nightly",
        "date": SNAPSHOT_DATE,
        "updated_date": UPDATED_DATE,
        "feeds": {
            name: {
                "recipe": recipes[name].name,
                "source": sources[name].name,
                **(
                    {"updated_source": updates[name].name}
                    if name in updates
                    else {}
                ),
            }
            for name in sorted(feeds)
        },
        "joins": JOIN_SPECS,
    }
    contract_path = directory / "contract.json"
    _write_json(contract_path, contract)
    independent_path = directory / "independent-joins.json"
    _write_json(
        independent_path, _independent_joins(feeds, updated_feeds)
    )
    return {
        "directory": directory,
        "feeds": feeds,
        "updated_feeds": updated_feeds,
        "contract": contract_path,
        "independent": independent_path,
        "sources": sources,
        "recipes": recipes,
        "updates": updates,
    }


def _trial_files(tmp: Path, fixture: dict, binary: Path, *, omit_asset=None):
    candidate = tmp / "candidate.json"
    _write_json(
        candidate,
        {
            "name": "synthetic-ceek",
            "revision": REVISION,
            "binary": str(binary),
            "binary_sha256": _sha256(binary),
        },
    )
    case = tmp / "case.json"
    _write_json(
        case,
        {
            "case": "cityhall",
            "scope": "Synthetic nine-feed City Hall refresh and joins.",
            "expected": [
                "Nine dated feeds refresh twice with preserved source IDs.",
                "Hotel contacts and the Chamber trace through exact joins.",
            ],
            "rejected": [
                "A missing feed is refused before work is created.",
                "An independent join mismatch is refused.",
            ],
            "scenario": str(MODULE),
        },
    )
    entries = [
        ("contract", fixture["contract"]),
        ("independent-joins", fixture["independent"]),
    ]
    for name in sorted(fixture["feeds"]):
        entries.append((f"feed-{name}", fixture["sources"][name]))
        entries.append((f"recipe-{name}", fixture["recipes"][name]))
    for name, path in fixture["updates"].items():
        entries.append((f"update-{name}", path))
    if omit_asset is not None:
        entries = [(name, path) for name, path in entries if name != omit_asset]
    assets = tmp / "assets.json"
    _write_json(
        assets,
        {
            "case": "cityhall",
            "assets": [
                {
                    "name": name,
                    "path": str(path),
                    "sha256": _sha256(path),
                }
                for name, path in entries
            ],
        },
    )
    ceilings = {
        "wall_s": 240,
        "searches": 100,
        "fetches": 200,
        "rounds": 60,
        "tokens": 4000,
        "spend": 0.0,
    }
    grant = tmp / "grant.json"
    _write_json(
        grant,
        {
            "grant": "synthetic-cityhall-1",
            "case": "cityhall",
            "revision": REVISION,
            "binary_sha256": _sha256(binary),
            "case_sha256": _sha256(case),
            "assets_sha256": _sha256(assets),
            "scenario_sha256": _sha256(MODULE),
            "ceilings": ceilings,
            "private_sentinels": [CANARY],
        },
    )
    return candidate, case, assets, grant, ceilings


class CityhallWorkflowTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.binary = _binary()
        cls._tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls._tmp.cleanup)
        cls.tmp = Path(cls._tmp.name)
        cls.fixture = write_fixture(cls.tmp / "fixture")
        cls.obs = run_case(
            cls.binary,
            contract=cls.fixture["contract"],
            independent_joins=cls.fixture["independent"],
            work=cls.tmp / "scenario-work",
            detailed=True,
        )

    def test_nine_feeds_refresh_twice_preserve_source_ids(self):
        obs = self.obs
        self.assertEqual(obs["contract"]["date"], SNAPSHOT_DATE)
        self.assertEqual(obs["contract"]["updated_date"], UPDATED_DATE)
        self.assertEqual(len(obs["feeds"]), 9)
        self.assertEqual(set(obs["feeds"]), set(self.fixture["feeds"]))
        self.assertEqual(
            obs["refresh"],
            {
                "runs": 2,
                "same_pin": True,
                "ids_preserved": True,
                "no_duplicates": True,
            },
        )
        for name, records in self.fixture["feeds"].items():
            feed = obs["feeds"][name]
            expected_ids = sorted(record["id"] for record in records)
            self.assertEqual(feed["pin"], feed["refresh_pin"])
            self.assertEqual(feed["documents"], len(records))
            self.assertTrue(feed["ids_preserved"])
            self.assertTrue(feed["refresh_same"])
            self.assertEqual(feed["source_ids"], expected_ids)
            self.assertEqual(feed["map_ids"], expected_ids)
            self.assertEqual(len(feed["map_ids"]), len(set(feed["map_ids"])))
            self.assertEqual(feed["describe"]["current"], feed["pin"])
            self.assertEqual(feed["map"]["at"], feed["pin"])

    def test_hotel_contacts_trace_to_bill_and_agenda(self):
        hotel = self.obs["joins"]["hotel-contacts-legislation"]
        self.assertTrue(hotel["matched_independent"])
        self.assertEqual(
            hotel["total"], HOTEL_ASSOC_CONTACTS + HOTEL_COUNCIL_CONTACTS
        )
        self.assertEqual(len(hotel["edges"]), hotel["total"])
        counts = Counter(
            item["left"]["metadata"]["client"] for item in hotel["traced"]
        )
        self.assertEqual(counts[HOTEL_ASSOC], HOTEL_ASSOC_CONTACTS)
        self.assertEqual(counts[HOTEL_COUNCIL], HOTEL_COUNCIL_CONTACTS)
        self.assertEqual(set(counts), {HOTEL_ASSOC, HOTEL_COUNCIL})
        self.assertEqual(sum(counts.values()), hotel["total"])
        for item in hotel["traced"]:
            left = item["left"]
            right = item["right"]
            self.assertEqual(left["metadata"]["source_id"], f"src-{left['document']}")
            self.assertTrue(
                left["origin"].startswith(
                    "https://example.test/cityhall/lobbying/"
                )
            )
            self.assertEqual(right["document"], "leg-1")
            self.assertEqual(right["metadata"]["bill"], BILL)
            self.assertEqual(right["metadata"]["source_id"], "src-leg-1")
            self.assertTrue(
                right["origin"].startswith(
                    "https://example.test/cityhall/legislation/"
                )
            )

        agenda = self.obs["joins"]["hotel-contacts-agenda"]
        self.assertTrue(agenda["matched_independent"])
        self.assertEqual(
            agenda["total"], HOTEL_ASSOC_CONTACTS + HOTEL_COUNCIL_CONTACTS
        )
        for item in agenda["traced"]:
            right = item["right"]
            self.assertEqual(right["document"], "agenda-1")
            self.assertEqual(right["metadata"]["date"], AGENDA_DATE)
            self.assertEqual(right["metadata"]["source_id"], "src-agenda-1")
            self.assertTrue(
                right["origin"].startswith("https://example.test/cityhall/agenda/")
            )

        bill_agenda = self.obs["joins"]["legislation-agenda"]
        self.assertTrue(bill_agenda["matched_independent"])
        self.assertEqual(bill_agenda["total"], 1)
        self.assertEqual(
            bill_agenda["edges"], [{"left": "leg-1", "right": "agenda-1"}]
        )

    def test_competing_entity_names_join_only_exact_matches(self):
        lobbying = self.obs["joins"]["chamber-lobbying"]
        self.assertTrue(lobbying["matched_independent"])
        by_left = defaultdict(list)
        for item in lobbying["traced"]:
            by_left[item["left"]["document"]].append(
                item["right"]["metadata"]["client"]
            )
        self.assertEqual(sorted(by_left["org-chamber"]), [CHAMBER, CHAMBER])
        self.assertEqual(by_left["org-chamber-decoy"], [COMPETING_CHAMBER])
        self.assertNotIn(COMPETING_CHAMBER, by_left["org-chamber"])
        self.assertNotIn(CHAMBER, by_left["org-chamber-decoy"])

        campaign = self.obs["joins"]["chamber-campaign"]
        self.assertTrue(campaign["matched_independent"])
        campaign_by_left = defaultdict(list)
        for item in campaign["traced"]:
            right = item["right"]
            self.assertEqual(right["metadata"]["source_id"], f"src-{right['document']}")
            self.assertTrue(
                right["origin"].startswith(
                    "https://example.test/cityhall/campaign/"
                )
            )
            campaign_by_left[item["left"]["document"]].append(
                right["metadata"]["donor"]
            )
        self.assertEqual(sorted(campaign_by_left["org-chamber"]), [CHAMBER, CHAMBER])
        self.assertEqual(
            campaign_by_left["org-chamber-decoy"], [COMPETING_CHAMBER]
        )

    def test_update_changes_revision_preserves_ids_and_old_pin(self):
        update = self.obs["update"]
        self.assertIsNotNone(update)
        self.assertEqual(update["date"], UPDATED_DATE)
        self.assertEqual(update["updated_feeds"], ["campaign"])
        self.assertTrue(update["all_pin_changed"])
        self.assertTrue(update["all_ids_preserved"])
        self.assertTrue(update["all_old_pins_readable"])
        campaign = update["feeds"]["campaign"]
        self.assertTrue(campaign["updated"])
        self.assertTrue(campaign["pin_changed"])
        self.assertTrue(campaign["ids_preserved"])
        self.assertTrue(campaign["old_pin_readable"])
        self.assertEqual(
            campaign["documents"],
            len(self.fixture["updated_feeds"]["campaign"]),
        )
        self.assertNotEqual(campaign["pin"], campaign["previous_pin"])
        old_document = campaign["old_document"]["document"]
        initial_map = {
            item["document"]: item
            for item in self.obs["feeds"]["campaign"]["map"]["documents"]
        }
        self.assertEqual(
            campaign["old_document"]["record_hash"],
            initial_map[old_document]["record_hash"],
        )
        for name in self.obs["feeds"]:
            if name == "campaign":
                continue
            self.assertFalse(update["feeds"][name]["updated"])
            self.assertEqual(
                update["feeds"][name]["pin"], self.obs["feeds"][name]["pin"]
            )
            self.assertFalse(update["feeds"][name]["pin_changed"])

        updated_campaign = update["joins"]["chamber-campaign"]
        self.assertTrue(updated_campaign["matched_independent"])
        self.assertEqual(updated_campaign["total"], 4)
        full_rights = sorted(
            edge["right"]
            for edge in updated_campaign["edges"]
            if edge["left"] == "org-chamber"
        )
        self.assertEqual(
            full_rights,
            ["gift-chamber-001", "gift-chamber-002", "gift-chamber-003"],
        )
        updated_hotel = update["joins"]["hotel-contacts-legislation"]
        self.assertEqual(
            updated_hotel["total"], HOTEL_ASSOC_CONTACTS + HOTEL_COUNCIL_CONTACTS
        )

    def test_missing_feed_and_wrong_feed_count_refused(self):
        with tempfile.TemporaryDirectory(prefix="cityhall-missing-") as temporary:
            tmp = Path(temporary)
            fixture = write_fixture(tmp / "fixture")
            missing_name = "planning"
            fixture["sources"][missing_name].unlink()
            work = tmp / "work"
            with self.assertRaises(CityhallError) as raised:
                run_case(
                    self.binary,
                    contract=fixture["contract"],
                    independent_joins=fixture["independent"],
                    work=work,
                    detailed=True,
                )
            self.assertIn("missing feed", str(raised.exception))
            self.assertIn(missing_name, str(raised.exception))
            self.assertFalse(work.exists())

            contract_value = json.loads(
                fixture["contract"].read_text(encoding="utf-8")
            )
            del contract_value["feeds"]["votes"]
            bad_contract = tmp / "contract-eight.json"
            _write_json(bad_contract, contract_value)
            work_two = tmp / "work-two"
            with self.assertRaises(CityhallError) as raised:
                run_case(
                    self.binary,
                    contract=bad_contract,
                    independent_joins=fixture["independent"],
                    work=work_two,
                    detailed=True,
                )
            self.assertIn("exactly 9 feeds", str(raised.exception))
            self.assertFalse(work_two.exists())

    def test_independent_join_mismatch_refused(self):
        with tempfile.TemporaryDirectory(prefix="cityhall-mismatch-") as temporary:
            tmp = Path(temporary)
            fixture = write_fixture(tmp / "fixture")
            independent = json.loads(
                fixture["independent"].read_text(encoding="utf-8")
            )
            join = independent["joins"]["hotel-contacts-legislation"]
            join["edges"] = join["edges"][:-1]
            join["total"] = len(join["edges"])
            bad_independent = tmp / "bad-independent.json"
            _write_json(bad_independent, independent)
            work = tmp / "work"
            with self.assertRaises(CityhallError) as raised:
                run_case(
                    self.binary,
                    contract=fixture["contract"],
                    independent_joins=bad_independent,
                    work=work,
                    detailed=True,
                )
            self.assertIn("independent join mismatch", str(raised.exception))

    def test_explicit_cli_paths_and_trials_redaction(self):
        with tempfile.TemporaryDirectory(prefix="cityhall-cli-") as temporary:
            tmp = Path(temporary)
            fixture = write_fixture(tmp / "fixture")
            work = tmp / "cli-work"
            command = [
                sys.executable,
                str(MODULE),
                "run",
                "--binary",
                str(self.binary),
                "--contract",
                str(fixture["contract"]),
                "--independent-joins",
                str(fixture["independent"]),
                "--work",
                str(work),
            ]
            result = subprocess.run(
                command, cwd=ROOT, capture_output=True, text=True, check=False
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            cli_obs = json.loads(result.stdout)
            self.assertEqual(len(cli_obs["feeds"]), 9)
            self.assertEqual(
                cli_obs["joins"]["hotel-contacts-legislation"]["total"],
                HOTEL_ASSOC_CONTACTS + HOTEL_COUNCIL_CONTACTS,
            )
            self.assertTrue(cli_obs["update"]["all_pin_changed"])

            missing = subprocess.run(
                [
                    sys.executable,
                    str(MODULE),
                    "run",
                    "--binary",
                    str(self.binary),
                    "--contract",
                    str(fixture["contract"]),
                    "--independent-joins",
                    str(tmp / "absent.json"),
                    "--work",
                    str(tmp / "never-work"),
                ],
                cwd=ROOT,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(missing.returncode, 0)
            self.assertIn("missing independent joins input", missing.stderr)
            self.assertNotIn("Traceback", missing.stderr)
            self.assertFalse((tmp / "never-work").exists())

        with tempfile.TemporaryDirectory(prefix="cityhall-trial-") as temporary:
            tmp = Path(temporary)
            fixture = write_fixture(tmp / "fixture")
            candidate, case, assets, grant, ceilings = _trial_files(
                tmp, fixture, self.binary
            )
            output = tmp / "private-output"
            info = preflight(
                candidate,
                case,
                assets,
                grant,
                ceilings=ceilings,
                output_dir=output,
            )
            self.assertTrue(info["ok"])
            self.assertFalse(output.exists())

            summary = run_trial(
                candidate, case, assets, grant, output, ceilings=ceilings
            )
            self.assertEqual(summary["status"], "complete")
            results = summary["results"]
            self.assertEqual(
                results["refresh"],
                {
                    "runs": 2,
                    "same_pin": True,
                    "ids_preserved": True,
                    "no_duplicates": True,
                },
            )
            self.assertEqual(
                results["joins"]["hotel-contacts-legislation"]["total"],
                HOTEL_ASSOC_CONTACTS + HOTEL_COUNCIL_CONTACTS,
            )
            self.assertTrue(results["update"]["pin_changed"])
            self.assertTrue(results["update"]["old_pins_readable"])
            self.assertTrue(results["update"]["joins_matched"])
            self.assertLessEqual(summary["usage"]["searches"], ceilings["searches"])
            self.assertLessEqual(summary["usage"]["fetches"], ceilings["fetches"])
            self.assertLessEqual(summary["usage"]["rounds"], ceilings["rounds"])

            results_text = json.dumps(results, ensure_ascii=False)
            for raw_value in (
                CANARY,
                HOTEL_ASSOC,
                HOTEL_COUNCIL,
                CHAMBER,
                "lobby-hotel-assoc-001",
                "src-leg-1",
                "https://example.test/cityhall",
            ):
                self.assertNotIn(raw_value, results_text)
            raw_names = {entry["name"] for entry in summary["raw"]}
            self.assertIn("observations.json", raw_names)
            raw_observations = (output / "raw" / "observations.json").read_text(
                encoding="utf-8"
            )
            self.assertIn(HOTEL_ASSOC, raw_observations)
            self.assertIn("lobby-hotel-assoc-001", raw_observations)

            verified = verify_trial(
                output, candidate, case, assets, grant, ceilings=ceilings
            )
            self.assertEqual(verified["results"], summary["results"])

            missing_tmp = tmp / "missing-asset"
            missing_tmp.mkdir()
            candidate_two, case_two, assets_two, grant_two, ceilings_two = (
                _trial_files(
                    missing_tmp,
                    fixture,
                    self.binary,
                    omit_asset="feed-planning",
                )
            )
            output_two = missing_tmp / "output"
            with self.assertRaises(TrialError) as raised:
                run_trial(
                    candidate_two,
                    case_two,
                    assets_two,
                    grant_two,
                    output_two,
                    ceilings=ceilings_two,
                )
            self.assertIn("missing asset: feed-planning", str(raised.exception))
            self.assertFalse((output_two / "summary.json").exists())


if __name__ == "__main__":
    unittest.main()
