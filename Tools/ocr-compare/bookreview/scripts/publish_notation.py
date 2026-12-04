#!/usr/bin/env python3
"""Apply opt-in notation rules, retain edits, then hash the final reading views.

Run after assemble.py and publish_book.py, including books without notation rules.
Raw OCR and source-review decisions are never changed by this publication step.
"""
import argparse
import hashlib
import json
import re
from datetime import datetime, timezone
from pathlib import Path

RULES = {
    'hillpeterson': [
        (r'\\(?:mathcal|cal|mathscr)\{[FIJ]\}|\\Im\b', r'\\mathcal{T}'),
        (r'\\mathscr\{T\}', r'\\mathcal{T}'),
        (r'd\s*\^\{?\\circ\}?\s*V\b', r'd\\mathcal{V}'),
        (r'\\dot\{(?:2|\\underline\{2\}|\\mathfrak\{[Dd]\})\}', r'\\dot{\\mathcal{Q}}'),
        (r'\\mathfrak\{D\}', r'\\mathcal{D}'),
    ],
}
MATH = re.compile(r'(\$\$.*?\$\$|\\\[.*?\\\]|(?<!\$)\$(?!\$).*?(?<!\$)\$(?!\$))', re.S)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def write_json(path, value):
    data = (json.dumps(value, indent=2, ensure_ascii=False) + '\n').encode()
    if path.exists() and path.read_bytes() == data:
        return
    tmp = path.with_suffix(path.suffix + '.partial')
    tmp.write_bytes(data)
    tmp.replace(path)


def publish(root, book_id, rules_key=None):
    if rules_key is not None and rules_key not in RULES:
        raise ValueError('Unknown notation_rules: ' + str(rules_key))
    rules = RULES.get(rules_key, [])
    parsed, rec = root / 'parsed', root / 'reconciliation'
    for path in [parsed / 'book-reconciled.md', parsed / 'EQUATIONS.md', parsed / 'equations.json']:
        if not path.is_file():
            raise FileNotFoundError(path)
    pages = sorted((parsed / 'reconciled-pages').glob('*.md'))
    if not pages:
        raise ValueError('No reconciled pages to publish')
    paths = [parsed / 'book-reconciled.md', parsed / 'EQUATIONS.md',
             *pages, *sorted((parsed / 'chapters').glob('*.md'))]

    def normalize(text):
        for pattern, replacement in rules:
            text = re.sub(pattern, replacement, text)
        return text

    changes = []
    for path in paths:
        before = path.read_bytes()
        edits = []

        def replace(match):
            after = normalize(match[0])
            if after != match[0]:
                edits.append(dict(offset=match.start(), before=match[0], after=after))
            return after

        after = MATH.sub(replace, before.decode()).encode()
        if after != before:
            path.write_bytes(after)
            changes.append(dict(path=str(path.relative_to(root)),
                                before_sha256=digest(before), after_sha256=digest(after), edits=edits))

    eqpath = parsed / 'equations.json'
    before = eqpath.read_bytes()
    equations, edits = json.loads(before), []
    for eq in equations:
        if eq.get('latex'):
            after = normalize(eq['latex'])
            if after != eq['latex']:
                edits.append(dict(id=eq['id'], before=eq['latex'], after=after))
                eq['latex'] = after
                # Retain the existing Hill–Peterson publication field contract.
                eq['notation_normalised'] = 'script F/I/J -> script T (thrust glyph)'
    if edits:
        write_json(eqpath, equations)
        changes.append(dict(path='parsed/equations.json', before_sha256=digest(before),
                            after_sha256=digest(eqpath.read_bytes()), edits=edits))

    if changes:
        history = rec / 'notation-publication-history.json'
        report = json.loads(history.read_text()) if history.exists() else dict(schema=1, runs=[])
        report['runs'].append(dict(created_utc=datetime.now(timezone.utc).isoformat(),
                                   book=book_id, notation_rules=rules_key, changes=changes))
        write_json(history, report)
    # A no-op rerun must not erase the evidence of the preceding normalization.
    report_path = rec / 'notation-normalisation.json'
    if changes or not report_path.exists():
        write_json(report_path, dict(book=book_id, notation_rules=rules_key,
            rules=[dict(pattern=p, replacement=r) for p, r in rules],
            math_spans_changed=sum(len(c['edits']) for c in changes),
            files_changed=sum(c['path'].endswith('.md') for c in changes),
            history='notation-publication-history.json' if changes else None))

    # Assembly's ledger precedes the catalogue/notation steps. Replace it only
    # after all final reading views have been published, even with no glyph rules.
    products = set(paths)
    products.update([root / 'INDEX.md', root / 'toc.json'])
    products.update(parsed / name for name in
                    ['equations.json', 'TABLES.md', 'tables.json', 'FIGURES.md', 'figures.json'])
    for pattern in ['*-selected.csv', '*-source-review.md', '*-source-review.json']:
        products.update((parsed / 'tables').glob(pattern))
    ledger = {str(p.relative_to(root)): digest(p.read_bytes()) for p in sorted(products) if p.is_file()}
    write_json(rec / 'published-hashes.json', ledger)
    return dict(changed_files=len(changes),
                changed_math_spans_or_records=sum(len(c['edits']) for c in changes),
                hashed_final_products=len(ledger))


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--books', type=Path, default=Path(__file__).resolve().parent / 'books.json')
    args = parser.parse_args()
    book = json.loads(args.books.read_text())['books'][0]
    print(json.dumps(publish(Path(book['root']), book['id'], book.get('notation_rules'))))
