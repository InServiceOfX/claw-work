#!/usr/bin/env python3
"""Replay directly inspected full-page fixtures after core/notation publication.

Opt in with books.json full_source_review (a corpus-relative curated directory).
Capture the final core publication once with --capture-baseline. Review records
bind source images, evidence and final-page fixtures to hashes. All guards run
before reading products are changed. Raw OCR and earlier decisions stay intact.
"""
import argparse
from collections import Counter
import csv
import hashlib
import io
import json
import posixpath
from pathlib import Path
import re

BASE_PRODUCTS = [
    'INDEX.md', 'parsed/book-reconciled.md', 'parsed/EQUATIONS.md',
    'parsed/equations.json', 'parsed/figures.json',
    'reconciliation/publication-summary.json', 'reconciliation/unresolved.json',
    'reconciliation/unreviewed-context.json',
]
TABLE_PRODUCTS = ['parsed/tables.json', 'parsed/TABLES.md']


def digest(data):
    return hashlib.sha256(data).hexdigest()


def encoded(value):
    return (json.dumps(value, indent=2, ensure_ascii=False) + '\n').encode()


def inside(root, rel):
    path = (root / rel).resolve()
    if Path(rel).is_absolute() or not path.is_relative_to(root.resolve()):
        raise ValueError('Path escapes corpus: ' + str(rel))
    return path


def checked(root, rel, expected):
    data = inside(root, rel).read_bytes()
    if digest(data) != expected:
        raise ValueError('Hash mismatch: ' + rel)
    return data


def load(path):
    return json.loads(path.read_bytes())


def put(path, data):
    if path.exists() and path.read_bytes() == data:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(path.suffix + '.partial')
    tmp.write_bytes(data)
    tmp.replace(path)


def review_dir(book):
    root = Path(book['root']).resolve()
    rel = book.get('full_source_review')
    if not rel:
        return root, None
    review = inside(root, rel)
    if not review.is_relative_to(root / 'curated'):
        raise ValueError('Review must live under curated/')
    return root, review


def capture_baseline(book):
    root, review = review_dir(book)
    if review is None:
        raise ValueError('No full_source_review configured')
    manifest = review / 'publication-baseline.json'
    if manifest.exists() or (review / 'publication-report.json').exists():
        raise ValueError('Baseline already exists; never replace review history')
    products = {rel: inside(root, rel).read_bytes() for rel in BASE_PRODUCTS}
    ledger = load(root / 'reconciliation/published-hashes.json')
    for rel, sha in ledger.items():
        checked(root, rel, sha)
    records = {}
    for rel, data in products.items():
        target = review / 'baseline' / rel
        put(target, data)
        records[rel] = dict(path=str(target.relative_to(root)), sha256=digest(data))
    put(manifest, encoded(dict(schema=1, products=records)))
    return dict(baseline_products=len(records))


def capture_table_baseline(book):
    """Extend an existing review without replacing its original baseline."""
    root, review = review_dir(book)
    if review is None or not (review / 'publication-baseline.json').exists():
        raise ValueError('Capture the publication baseline first')
    manifest = review / 'table-publication-baseline.json'
    if manifest.exists():
        raise ValueError('Table baseline already exists; never replace review history')
    report = review / 'publication-report.json'
    if report.exists() and set(TABLE_PRODUCTS) & set(load(report)['outputs']):
        raise ValueError('Cannot capture already overlaid table products')
    hashes = load(root / 'reconciliation/published-hashes.json')
    products = {}
    for rel in TABLE_PRODUCTS:
        if rel not in hashes:
            raise ValueError('Table product is not covered by publication hashes: ' + rel)
        products[rel] = checked(root, rel, hashes[rel])
    records = {}
    for rel, data in products.items():
        target = review / 'table-baseline' / rel
        put(target, data)
        records[rel] = dict(path=str(target.relative_to(root)), sha256=digest(data))
    put(manifest, encoded(dict(schema=1, products=records)))
    return dict(table_baseline_products=len(records))


def page_body(data):
    parts = data.decode().split('\n\n', 3)
    if len(parts) != 4 or not parts[0].startswith('# PDF page '):
        raise ValueError('Malformed reviewed page fixture')
    return parts[3].strip()


def aggregate_links(text):
    def replace(match):
        link = match[1]
        if link.startswith(('../', './')):
            target = posixpath.normpath(posixpath.join('parsed/reconciled-pages', link))
            link = posixpath.relpath(target, 'parsed')
        return '](' + link + ')'
    return re.sub(r'\]\(([^)\s]+)\)', replace, text)


def table_markdown(rows):
    def row(cells):
        return '| ' + ' | '.join(c.replace('|', r'\|').replace('\n', '<br>') for c in cells) + ' |'
    return '\n'.join([row(rows[0]), row(['---'] * len(rows[0])), *[row(r) for r in rows[1:]]])


def publish(book):
    root, review = review_dir(book)
    if review is None:
        return dict(enabled=False)
    review_rel = str(review.relative_to(root))
    pages = load(review / 'page-reviews.json')
    figures = load(review / 'figure-reviews.json')
    supplemental_path = review / 'supplemental-figures.json'
    supplemental = load(supplemental_path) if supplemental_path.exists() else []
    supplemental_tables_path = review / 'supplemental-tables.json'
    supplemental_tables = load(supplemental_tables_path) if supplemental_tables_path.exists() else []
    table_path = review / 'table-reviews.json'
    tables = load(table_path) if table_path.exists() else {}
    overrides_path = review / 'equation-reviews.json'
    overrides = load(overrides_path) if overrides_path.exists() else {}
    index_patches_path = review / 'index-patches.json'
    index_patches = load(index_patches_path) if index_patches_path.exists() else []
    base_manifest = load(review / 'publication-baseline.json')['products']
    if set(base_manifest) != set(BASE_PRODUCTS):
        raise ValueError('Incomplete publication baseline')
    base = {rel: checked(root, row['path'], row['sha256'])
            for rel, row in base_manifest.items()}
    table_base_path = review / 'table-publication-baseline.json'
    if table_base_path.exists():
        table_manifest = load(table_base_path)['products']
        if set(table_manifest) != set(TABLE_PRODUCTS):
            raise ValueError('Incomplete table publication baseline')
        base.update({rel: checked(root, row['path'], row['sha256'])
                     for rel, row in table_manifest.items()})
    report_path = review / 'publication-report.json'
    previous = load(report_path).get('outputs', {}) if report_path.exists() else {}
    for rel, data in base.items():
        if digest(inside(root, rel).read_bytes()) not in {digest(data), previous.get(rel)}:
            raise ValueError('Publication changed outside saved review: ' + rel)
    hashes = load(root / 'reconciliation/published-hashes.json')
    for rel, sha in hashes.items():
        checked(root, rel, sha)
    expected = book['expected_pdf_pages']
    if not pages or any(k != f'{p["pdf_page"]:04d}' or not 1 <= p['pdf_page'] <= expected
                        for k, p in pages.items()):
        raise ValueError('Invalid reviewed page identities')
    reviewed_numbers = {p['pdf_page'] for p in pages.values()}
    objects = load(root / 'parsed/objects.json')
    # Source inspection can discover panels that the OCR object inventory omitted.
    # Add them only to this publication view; raw extraction and baselines stay intact.
    occupied = {o['id'] for o in objects} | {f['id'] for f in json.loads(base['parsed/figures.json'])}
    if supplemental_tables and not table_base_path.exists():
        raise ValueError('Supplemental tables require preserved table catalogues')
    occupied.update(t['id'] for t in json.loads(base.get('parsed/tables.json', b'[]')))
    for s, kinds in [(s, ('Figure', 'Picture')) for s in supplemental] + [
            (s, ('Table',)) for s in supplemental_tables]:
        if (s['id'] in occupied or s['kind'] not in kinds
                or s['pdf_page'] not in reviewed_numbers or not s.get('reason')):
            raise ValueError('Invalid supplemental object identity: ' + s['id'])
        occupied.add(s['id'])
        p = pages[f'{s["pdf_page"]:04d}']
        evidence = p.get('additional_evidence', {})
        if (not inside(root, s['crop']).is_relative_to(review / 'evidence')
                or s['crop'] not in evidence or s['source_evidence'] not in evidence
                or s['crop'] == s['source_evidence']):
            raise ValueError('Supplemental crop and full source need page evidence')
        checked(root, s['crop'], evidence[s['crop']])
        checked(root, s['source_evidence'], evidence[s['source_evidence']])
        if s['kind'] == 'Table':
            if (s['source_crop'] != s['crop'] or s['selected_csv'] not in evidence
                    or not inside(root, s['selected_csv']).is_relative_to(review / 'evidence')):
                raise ValueError('Supplemental table needs source-associated reviewed CSV evidence')
            checked(root, s['selected_csv'], evidence[s['selected_csv']])
    objects = objects + supplemental + supplemental_tables
    visual_ids = {o['id'] for o in objects if o['pdf_page'] in reviewed_numbers
                  and o['kind'] in ('Figure', 'Picture')}
    if set(figures) != visual_ids:
        raise ValueError('Every visual object on a reviewed page needs a direct record')
    table_ids = {o['id'] for o in objects if o['pdf_page'] in reviewed_numbers and o['kind'] == 'Table'}
    if set(tables) != table_ids:
        raise ValueError('Every table on a reviewed page needs a direct record')
    outputs, bodies = {}, {}
    for key, p in pages.items():
        checked(root, p['source_image'], p['source_image_sha256'])
        for rel, sha in p.get('additional_evidence', {}).items():
            checked(root, rel, sha)
        fixture = checked(root, p['reviewed_page'], p['reviewed_reading_sha256'])
        if any(c < 32 and c not in (9, 10) for c in fixture):
            raise ValueError('Control character in reviewed transcription')
        if not inside(root, p['reviewed_page']).is_relative_to(review / 'pages'):
            raise ValueError('Page fixture must live inside review/pages')
        target = f'parsed/reconciled-pages/{key}.md'
        if digest(inside(root, target).read_bytes()) not in {
                p['baseline_reading_sha256'], previous.get(target)}:
            raise ValueError('Reading page changed outside saved review: ' + target)
        if not re.fullmatch(rf'# PDF page {p["pdf_page"]}(?: ·[^\n]*)?',
                            fixture.decode().split('\n', 1)[0]):
            raise ValueError('Fixture page identity mismatch')
        actual_ids = {o['id'] for o in objects if o['pdf_page'] == p['pdf_page']
                      and o['kind'] in ('Figure', 'Picture')}
        if set(p['figure_ids']) != actual_ids:
            raise ValueError('Page visual inventory mismatch')
        outputs[target] = fixture
        bodies[p['pdf_page']] = page_body(fixture)
    for s in supplemental:
        crop_link = posixpath.relpath(s['crop'], 'parsed/reconciled-pages')
        image_links = re.findall(r'!\[[^\]]*\]\(([^)\s]+)\)', bodies[s['pdf_page']])
        if image_links.count(crop_link) != 1:
            raise ValueError('Supplemental figure must appear once in its reading page')
    for ident, f in figures.items():
        if f['id'] != ident or f['pdf_page'] not in reviewed_numbers:
            raise ValueError('Figure identity mismatch: ' + ident)
        checked(root, f['source_image'], f['source_image_sha256'])
        checked(root, f['original_crop'], f['original_crop_sha256'])
        obj = next(o for o in objects if o['id'] == ident)
        if obj['pdf_page'] != f['pdf_page'] or obj['crop'] != f['original_crop']:
            raise ValueError('Figure source association mismatch: ' + ident)
        page = pages[f'{f["pdf_page"]:04d}']
        if any(f[key] != page[key] for key in ('source_image', 'source_image_sha256')):
            raise ValueError('Figure/page source mismatch: ' + ident)
    table_catalogue = (json.loads(base['parsed/tables.json']) if table_base_path.exists()
                       else load(root/'parsed/tables.json') if tables else [])
    table_catalogue.extend(dict(t, extraction_method='direct source-review supplement')
                           for t in supplemental_tables)
    table_catalogue.sort(key=lambda t: t['pdf_page'])
    table_index = {t['id']: t for t in table_catalogue}
    for ident, t in tables.items():
        obj = next(o for o in objects if o['id'] == ident)
        page = pages[f'{t["pdf_page"]:04d}']
        if t['id'] != ident or obj['pdf_page'] != t['pdf_page']:
            raise ValueError('Table identity mismatch: ' + ident)
        if any(t[key] != page[key] for key in ('source_image', 'source_image_sha256')):
            raise ValueError('Table/page source mismatch: ' + ident)
        checked(root, t['source_image'], t['source_image_sha256'])
        checked(root, t['source_crop'], t['source_crop_sha256'])
        selected = table_index[ident]
        if t['selected_csv'] != selected['selected_csv'] or t['source_crop'] != selected['source_crop']:
            raise ValueError('Table source/data association mismatch: ' + ident)
        data = checked(root, t['selected_csv'], t['selected_csv_sha256'])
        if list(csv.reader(io.StringIO(data.decode()))) != t['rows'] or selected['selected_rows'] != t['rows']:
            raise ValueError('Reviewed table disagrees with selected cells: ' + ident)
        if selected.get('footnotes', []) != t['footnotes'] or selected['caption'] != t['caption']:
            raise ValueError('Reviewed table notes/caption disagree: ' + ident)
        rows = t['rows']
        if 'cells_after' in t:
            correction = t['cells_after']
            csv_rel = correction['selected_csv']
            evidence = page.get('additional_evidence', {})
            if (not table_base_path.exists() or not correction.get('reason')
                    or not inside(root, csv_rel).is_relative_to(review / 'evidence')
                    or csv_rel == t['selected_csv']
                    or evidence.get(csv_rel) != correction['selected_csv_sha256']):
                raise ValueError('Table cell correction needs baseline, reason and separate page-bound CSV evidence')
            corrected = checked(root, csv_rel, correction['selected_csv_sha256'])
            rows = correction['rows']
            if (not isinstance(rows, list) or not rows or not isinstance(rows[0], list)
                    or not rows[0] or any(not isinstance(row, list) or len(row) != len(rows[0])
                    or any(not isinstance(cell, str) for cell in row) for row in rows)
                    or list(csv.reader(io.StringIO(corrected.decode()))) != rows):
                raise ValueError('Corrected table CSV and cells disagree: ' + ident)
            selected.update(selected_rows=rows, selected_csv=csv_rel)
        if t['reading_table'] != table_markdown(rows):
            raise ValueError('Reading table differs from reviewed cells: ' + ident)
        if bodies[t['pdf_page']].count(t['reading_table']) != 1:
            raise ValueError('Reviewed table missing or duplicated in reading page: ' + ident)
        if 'caption_after' in t:
            if (not table_base_path.exists() or not isinstance(t['caption_after'], str)
                    or not t['caption_after'].strip() or not t.get('notes')):
                raise ValueError('Table caption correction needs baseline and source-review notes')
            selected['caption'] = t['caption_after']
        if table_base_path.exists():
            selected['full_page_review'] = dict(ledger=review_rel + '/table-reviews.json', record=t)
    if table_base_path.exists():
        tablemd = [f'# {book["title"]} — table data', '',
                   'Selected cells and caption associations link to their source reviews. '
                   'Full-page corrections retain earlier CSVs and decisions as historical evidence.', '',
                   '| PDF page | Printed | Table / caption | Status | Data | Notes | Source |',
                   '|---:|---:|---|---|---|---|---|']
        for t in table_catalogue:
            csv_rel = t['selected_csv']
            original_csv = t.get('full_page_review', {}).get('record', {}).get('selected_csv', csv_rel)
            prior = original_csv.removesuffix('-selected.csv') + '-source-review.md'
            notes = f'[Earlier review](../{prior})' if inside(root, prior).exists() else ''
            if t['id'] in tables:
                notes += f' [Full-page recheck](../{review_rel}/table-reviews.json)'
            caption = (t['caption'] or '(no printed caption)').replace('|', '/').replace('\n', ' ')
            tablemd.append(f'| {t["pdf_page"]} | {t.get("printed_page", "")} | {caption} | '
                           f'{t["status"]} | [CSV](../{csv_rel}) | {notes} | [Image](../{t["source_crop"]}) |')
        outputs['parsed/tables.json'] = encoded(table_catalogue)
        outputs['parsed/TABLES.md'] = ('\n'.join(tablemd) + '\n').encode()
    equations = json.loads(base['parsed/equations.json'])
    eq_ids = {e['id'] for e in equations}
    if not set(overrides) <= eq_ids:
        raise ValueError('Unknown equation override')
    eqmd = [f'# {book["title"]} — display equations', '',
            'Historical decisions and raw readings are retained in equations.json. '
            'Full-page source comparison is recorded separately for inspected pages.', '']
    last_page = None
    compact = lambda s: re.sub(r'\s+', '', s)
    for e in equations:
        if e['id'] in overrides:
            r = overrides[e['id']]
            if e['latex'] != r['before'] or e['pdf_page'] not in bodies:
                raise ValueError('Equation override baseline/page mismatch: ' + e['id'])
            e['latex'] = r['after']
            if 'printed_labels' in r:
                e['printed_labels'] = r['printed_labels']
        if e['pdf_page'] in bodies:
            displays = re.findall(r'\$\$(.*?)\$\$', bodies[e['pdf_page']], re.S)
            if compact(e['latex']) not in {compact(s) for s in displays}:
                raise ValueError('Reviewed equation differs from final page: ' + e['id'])
            e['full_page_review'] = review_rel + '/page-reviews.json'
        if e['pdf_page'] != last_page:
            eqmd += [f'## PDF page {e["pdf_page"]} · printed {e.get("printed_page", "")}', '']
            last_page = e['pdf_page']
        eqmd += [f'`{e["id"]}` — {e["decision"]} — [crop](../{e["crop"]})', '']
        if 'full_page_review' in e:
            eqmd += [f'[Full-page source comparison](../{e["full_page_review"]})', '']
        eqmd += ['$$', e['latex'], '$$', '']
    outputs['parsed/equations.json'] = encoded(equations)
    outputs['parsed/EQUATIONS.md'] = ('\n'.join(eqmd) + '\n').encode()
    fig_index = json.loads(base['parsed/figures.json'])
    fig_index.extend(dict(s, extraction_method='direct source-review supplement') for s in supplemental)
    fig_index.sort(key=lambda f: f['pdf_page'])
    figmd = [f'# {book["title"]} — figures and pictures', '',
             'Direct reviews are distinguished from prior model descriptions. '
             'Use full-page sources when a crop clips a caption.', '']
    for f in fig_index:
        direct = figures.get(f['id'])
        if direct:
            f.update(description=direct['description'], visible_labels=direct.get('visible_labels', []),
                     axes=direct.get('axes', []), review_confidence=None,
                     review_unresolved=direct.get('source_limits', []),
                     review_method='direct source-image comparison', source_review=direct)
            if 'caption' in direct:
                f['caption'] = direct['caption']
        figmd += [f'## {f["id"]} · PDF {f["pdf_page"]} · printed {f.get("printed_page", "")}', '',
                  f'![Source crop](../{f["crop"]})', '', f.get('caption') or '', '',
                  ('Direct source comparison: ' if direct else 'Prior model description: ')
                  + (f.get('description') or '(No description available.)'), '']
        if direct:
            figmd += [f'[Full page](../{direct["source_image"]}) · '
                      f'[Review record](../{review_rel}/figure-reviews.json)', '',
                      'Crop coverage: ' + direct.get('crop_completeness', ''), '',
                      'Visible labels: ' + ', '.join(direct.get('visible_labels', [])), '']
            figmd += ['Source limit: ' + s + '\n' for s in direct.get('source_limits', [])]
    outputs['parsed/figures.json'] = encoded(fig_index)
    outputs['parsed/FIGURES.md'] = ('\n'.join(figmd) + '\n').encode()
    unresolved = [x for x in json.loads(base['reconciliation/unresolved.json'])
                  if x.get('id') not in figures]
    context = [x for x in json.loads(base['reconciliation/unreviewed-context.json'])
               if not (x.get('kind') == 'text' and x['pdf_page'] in reviewed_numbers)
               and x.get('id') not in figures]
    summary = json.loads(base['reconciliation/publication-summary.json'])
    coverage = dict(reviewed_pages=len(pages), expected_pages=expected,
                    remaining_pages=expected-len(pages), reviewed_visual_objects=len(figures),
                    supplemental_visual_objects=len(supplemental),
                    supplemental_table_grids=len(supplemental_tables),
                    reviewed_tables=len(tables),
                    corrected_table_grids=sum('cells_after' in t for t in tables.values()),
                    equation_overrides=len(overrides), ledger=review_rel + '/page-reviews.json')
    complete = len(pages) == expected and not unresolved and not context
    status = ('full supplied-source review complete within recorded source limits' if complete
              else 'full source review in progress')
    summary.update(status=status, unresolved_records=len(unresolved),
                   unreviewed_context=dict(Counter(x['kind'] for x in context)),
                   full_source_review=coverage)
    for rel, value in [('publication-summary.json', summary), ('unresolved.json', unresolved),
                       ('unreviewed-context.json', context)]:
        outputs['reconciliation/' + rel] = encoded(value)
    source_limits = [dict(id=k, pdf_page=f['pdf_page'], limits=f['source_limits'])
                     for k, f in figures.items() if f.get('source_limits')]
    outputs['reconciliation/full-source-review.json'] = encoded(dict(
        **coverage, status=status, figure_source_limits=source_limits,
        page_notes='Consult each page ledger for printed defects and other source observations.'))
    index = base['INDEX.md'].decode()
    for patch in index_patches:
        if not patch['source_pages'] or not set(patch['source_pages']) <= reviewed_numbers:
            raise ValueError('Index correction needs reviewed source pages')
        if index.count(patch['before']) != 1:
            raise ValueError('Index correction anchor is not unique')
        index = index.replace(patch['before'], patch['after'], 1)
    index = re.sub(r'Review status: \*\*.*?\*\*; \d+ unresolved records\.',
                   f'Review status: **{status}**; {len(unresolved)} unresolved records.', index)
    index = re.sub(r'General prose(?:: | has )[^\n]*',
                   f'General prose: {expected-len(pages)} pages await full source comparison.', index)
    heading, rest = index.split('\n', 1)
    notice = (f'Full source comparison: **{len(pages)}/{expected} pages**, {len(figures)} visual objects. '
              f'[Current coverage](reconciliation/full-source-review.json) · '
              f'[Page evidence]({review_rel}/page-reviews.json). '
              'Earlier review counts in retained notes/provenance describe earlier passes.')
    if (review/'README.md').is_file():
        notice += f' [Scope and source limits]({review_rel}/README.md).'
    outputs['INDEX.md'] = (heading + '\n\n' + notice + '\n' + rest).encode()
    aggregate = base['parsed/book-reconciled.md'].decode()
    pieces = re.split(r'(?m)(?=^## PDF page \d+(?: ·[^\n]*)?$)', aggregate)
    seen = set()
    for i in range(1, len(pieces)):
        m = re.match(r'## PDF page (\d+)(?: ·[^\n]*)?(?=\n|$)', pieces[i])
        n = int(m[1])
        if n in seen:
            raise ValueError('Duplicate aggregate page')
        seen.add(n)
        if n in bodies:
            pieces[i] = (m[0] + f'\n\n[Page, source and decisions](reconciled-pages/{n:04d}.md)'
                         + '\n\n' + aggregate_links(bodies[n]) + '\n\n')
    if seen != set(range(1, expected+1)):
        raise ValueError('Aggregate page inventory mismatch')
    pieces[0] = re.sub(r'Status: \*\*.*?\*\*\. \d+ unresolved records\.',
                       f'Status: **{status}**. {len(unresolved)} unresolved records.', pieces[0])
    pieces[0] += f'Full source comparison: {len(pages)}/{expected} pages; [evidence](../{review_rel}/page-reviews.json).\n\n'
    outputs['parsed/book-reconciled.md'] = ''.join(pieces).encode()
    # No product write occurs before all source, fixture and cross-view checks pass.
    final_hashes = dict(hashes)
    final_hashes.update({rel: digest(data) for rel, data in outputs.items()})
    report = dict(schema=1, coverage=coverage, outputs={rel: digest(data) for rel, data in outputs.items()},
                  inputs={str(p.relative_to(root)): digest(p.read_bytes()) for p in
                          [review/'page-reviews.json', review/'figure-reviews.json',
                           review/'publication-baseline.json', *([overrides_path] if overrides_path.exists() else []),
                           *([table_path] if table_path.exists() else []),
                           *([table_base_path] if table_base_path.exists() else []),
                           *([supplemental_path] if supplemental_path.exists() else []),
                           *([supplemental_tables_path] if supplemental_tables_path.exists() else []),
                           *([index_patches_path] if index_patches_path.exists() else [])]})
    for rel, data in outputs.items():
        put(inside(root, rel), data)
    put(root/'reconciliation/published-hashes.json', encoded(final_hashes))
    put(report_path, encoded(report))
    return dict(enabled=True, **coverage, hashed_final_products=len(final_hashes))


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--books', type=Path, default=Path(__file__).resolve().parent/'books.json')
    capture = parser.add_mutually_exclusive_group()
    capture.add_argument('--capture-baseline', action='store_true')
    capture.add_argument('--capture-table-baseline', action='store_true')
    args = parser.parse_args()
    book = load(args.books)['books'][0]
    action = (capture_baseline if args.capture_baseline else
              capture_table_baseline if args.capture_table_baseline else publish)
    print(json.dumps(action(book)))
