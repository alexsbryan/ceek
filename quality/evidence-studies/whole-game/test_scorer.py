"""test_scorer.py: the scorer's name and case readers on the forms that misread them (FINDINGS §41, 934a5280).

    python3 -I test_scorer.py      # exits 1 and names each failing check

No test runner: plain checks, so the study's harness needs nothing installed.
"""
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import scorer  # noqa: E402

CASES = {
    "2006-025": {"cite": "552 u.s. 482", "parties": scorer.parties(
        "Alicia G. Limtiaco, Attorney General Of Guam V. Felix P. Camacho, Governor Of Guam")},
    "1958-011": {"cite": "357 u.s. 1", "parties": scorer.parties("Rogers, Attorney General, V. Quan Et Al.")},
    "1970-087": {"cite": "400 u.s. 1", "parties": scorer.parties("United States V. Korpan")},
    "1971-001": {"cite": "401 u.s. 1", "parties": scorer.parties("United States V. Smith")},
}

CHECKS = [
    # names: a name annotated in parentheses keeps its surname (co-dissenters-0441, PD-mh-r2)
    ("surname, annotated", scorer.surname("John Paul Stevens (dissenting in part)"), "stevens"),
    ("surname, annotated with suffix", scorer.surname("Samuel A. Alito, Jr. (dissenting in part)"), "alito"),
    ("surname, plain", scorer.surname("Samuel A. Alito, Jr."), "alito"),
    ("surname, title", scorer.surname("Mr. Justice Harlan"), "harlan"),
    # cases: a standard short title resolves when the caption carries first names or offices (934a5280)
    ("case, short title", scorer.case_of("Limtiaco v. Camacho", CASES), "2006-025"),
    ("case, full caption", scorer.case_of("Alicia G. Limtiaco, Attorney General of Guam v. Felix P. Camacho", CASES),
     "2006-025"),
    ("case, short title already resolving", scorer.case_of("Rogers v. Quan", CASES), "1958-011"),
    ("case, one shared party head stays ambiguous", scorer.case_of("United States v. Jones", CASES)[:1], "?"),
    ("case, by party heads", scorer.case_of("United States v. Korpan", CASES), "1970-087"),
]

failed = [(name, got, want) for name, got, want in CHECKS if got != want]
for name, got, want in failed:
    print(f"FAIL {name}: got {got!r}, want {want!r}")
print(f"{len(CHECKS) - len(failed)}/{len(CHECKS)} passed")
sys.exit(1 if failed else 0)
