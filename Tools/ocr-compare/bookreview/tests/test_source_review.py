"""Source review must survive replay without overwriting changed evidence."""
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
from publish_source_review import capture_baseline, capture_table_baseline, digest, encoded, publish


class SourceReviewTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.rel = 'curated/full-review'
        self.book = dict(root=str(self.root), full_source_review=self.rel,
                         expected_pdf_pages=2, title='Synthetic book', id='test')
        self.fixture = ('# PDF page 1 · printed 1\n\n[Source](../../sources/1.jpg)\n\n'
                        'Source-compared transcription.\n\n$$E=2$$\n\n'
                        '![Diagram](../crops/1.png)\n')
        self.files = {
            'INDEX.md': '# Synthetic book\n\nReview status: **core**; 1 unresolved records.\n'
                        '\nGeneral prose: 2 pages retain OCR.\n',
            'parsed/book-reconciled.md': '# Synthetic book\n\nStatus: **core**. 1 unresolved records.\n\n'
                        '## PDF page 1 · printed 1\n\nold one\n\n'
                        '## PDF page 2 · printed 2\n\nold two\n',
            'parsed/EQUATIONS.md': 'Old equations\n',
            'parsed/FIGURES.md': 'Old figures\n',
            'parsed/reconciled-pages/0001.md': 'old one',
            'parsed/reconciled-pages/0002.md': 'old two',
            'parsed/pages/0001.md': 'raw OCR must stay unchanged',
            'sources/1.jpg': 'synthetic source bytes', 'parsed/crops/1.png': 'synthetic crop bytes',
            self.rel + '/pages/0001.md': self.fixture,
        }
        for rel, data in self.files.items():
            self.write(rel, data.encode())
        self.json('parsed/objects.json', [dict(id='f1', pdf_page=1, kind='Figure', crop='parsed/crops/1.png')])
        self.json('parsed/equations.json', [dict(id='e1', pdf_page=1, printed_page=1, latex='E=1',
                        marker='E=1', nougat='E=2', crop='parsed/crops/1.png', decision='prior decision')])
        self.json('parsed/figures.json', [dict(id='f1', pdf_page=1, printed_page=1, kind='Figure',
                        crop='parsed/crops/1.png', description='wrong arrow', caption='wrong caption')])
        self.json('reconciliation/publication-summary.json', dict(status='core', unresolved_records=1))
        self.json('reconciliation/unresolved.json', [dict(id='f1', pdf_page=1, kind='Figure')])
        self.json('reconciliation/unreviewed-context.json', [dict(id='t1', pdf_page=1, kind='text'),
                        dict(id='t2', pdf_page=2, kind='text')])
        self.json(self.rel + '/page-reviews.json', {'0001': dict(pdf_page=1,
                        source_image='sources/1.jpg', source_image_sha256=self.sha('sources/1.jpg'),
                        additional_evidence={}, reviewed_page=self.rel+'/pages/0001.md',
                        reviewed_reading_sha256=self.sha(self.rel+'/pages/0001.md'),
                        baseline_reading_sha256=self.sha('parsed/reconciled-pages/0001.md'), figure_ids=['f1'])})
        self.json(self.rel + '/figure-reviews.json', {'f1': dict(id='f1', pdf_page=1,
                        source_image='sources/1.jpg', source_image_sha256=self.sha('sources/1.jpg'),
                        original_crop='parsed/crops/1.png', original_crop_sha256=self.sha('parsed/crops/1.png'),
                        description='correct arrow', caption='source caption', visible_labels=['u_theta'],
                        source_limits=['blurred corner'], crop_completeness='caption is on full page')})
        self.json(self.rel + '/equation-reviews.json', {'e1': dict(before='E=1', after='E=2')})
        from publish_source_review import BASE_PRODUCTS
        paths = BASE_PRODUCTS + ['parsed/FIGURES.md', 'parsed/reconciled-pages/0001.md',
                                  'parsed/reconciled-pages/0002.md']
        self.json('reconciliation/published-hashes.json', {rel: self.sha(rel) for rel in paths})
        capture_baseline(self.book)

    def write(self, rel, data):
        path = self.root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)

    def json(self, rel, value):
        self.write(rel, encoded(value))

    def sha(self, rel):
        return digest((self.root / rel).read_bytes())

    def read(self, rel):
        return json.loads((self.root / rel).read_bytes())

    def snapshot(self):
        return {str(p.relative_to(self.root)): p.read_bytes() for p in self.root.rglob('*') if p.is_file()}

    def rejected_without_writes(self):
        before = self.snapshot()
        with self.assertRaises(ValueError):
            publish(self.book)
        self.assertEqual(before, self.snapshot())

    def add_table(self):
        rows = [['Symbol', 'Value'], ['heat', '−3']]
        csv_path = 'parsed/tables/t1-selected.csv'
        self.write(csv_path, 'Symbol,Value\nheat,−3\n'.encode())
        grid = '| Symbol | Value |\n| --- | --- |\n| heat | −3 |'
        fixture_rel = self.rel+'/pages/0001.md'
        self.write(fixture_rel, (self.fixture+'\n'+grid+'\n').encode())
        pages = self.read(self.rel+'/page-reviews.json')
        pages['0001']['reviewed_reading_sha256'] = self.sha(fixture_rel)
        self.json(self.rel+'/page-reviews.json', pages)
        objects = self.read('parsed/objects.json')
        objects.append(dict(id='t1', pdf_page=1, kind='Table', crop='parsed/crops/1.png'))
        self.json('parsed/objects.json', objects)
        self.json('parsed/tables.json', [dict(id='t1', pdf_page=1, printed_page=1, status='prior review',
                         selected_csv=csv_path, selected_rows=rows,
                         source_crop='parsed/crops/1.png', caption='Synthetic table', footnotes=[])])
        self.write('parsed/TABLES.md', b'Old table catalogue\n')
        self.json(self.rel+'/table-reviews.json', {'t1': dict(id='t1', pdf_page=1,
                         source_image='sources/1.jpg', source_image_sha256=self.sha('sources/1.jpg'),
                         source_crop='parsed/crops/1.png', source_crop_sha256=self.sha('parsed/crops/1.png'),
                         selected_csv=csv_path, selected_csv_sha256=self.sha(csv_path), rows=rows,
                         caption='Synthetic table', footnotes=[], reading_table=grid)})
        hashes = self.read('reconciliation/published-hashes.json')
        hashes.update({p: self.sha(p) for p in [csv_path, 'parsed/tables.json', 'parsed/TABLES.md']})
        self.json('reconciliation/published-hashes.json', hashes)

    def test_replay_keeps_views_evidence_and_partial_scope_consistent(self):
        result = publish(self.book)
        self.assertEqual(result['remaining_pages'], 1)
        self.assertEqual((self.root/'parsed/reconciled-pages/0001.md').read_text(), self.fixture)
        whole = (self.root/'parsed/book-reconciled.md').read_text()
        self.assertIn('![Diagram](crops/1.png)', whole)
        self.assertIn('old two', whole)
        self.assertNotIn('old one', whole)
        eq = self.read('parsed/equations.json')[0]
        self.assertEqual((eq['latex'], eq['marker']), ('E=2', 'E=1'))
        fig = self.read('parsed/figures.json')[0]
        self.assertEqual((fig['description'], fig['caption']), ('correct arrow', 'source caption'))
        self.assertEqual(fig['source_review']['source_limits'], ['blurred corner'])
        self.assertEqual(self.read('reconciliation/unresolved.json'), [])
        self.assertEqual(self.read('reconciliation/publication-summary.json')['status'], 'full source review in progress')
        self.assertEqual(self.read('reconciliation/unreviewed-context.json'), [dict(id='t2', pdf_page=2, kind='text')])
        self.assertEqual((self.root/'parsed/pages/0001.md').read_text(), self.files['parsed/pages/0001.md'])
        self.assertEqual(self.read(self.rel+'/baseline/parsed/figures.json')[0]['description'], 'wrong arrow')
        for rel, sha in self.read('reconciliation/published-hashes.json').items():
            self.assertEqual(sha, self.sha(rel))
        before = self.snapshot()
        publish(self.book)
        self.assertEqual(before, self.snapshot())

    def test_changed_source_refused_before_writes(self):
        self.write('sources/1.jpg', b'changed source')
        self.rejected_without_writes()

    def set_front_matter_headers(self):
        fixture = self.rel+'/pages/0001.md'
        self.write(fixture, self.fixture.replace(' · printed 1', '').encode())
        pages = self.read(self.rel+'/page-reviews.json')
        pages['0001']['reviewed_reading_sha256'] = self.sha(fixture)
        self.json(self.rel+'/page-reviews.json', pages)
        # Model a captured book whose opening pages have no printed folios.
        for rel in ('parsed/book-reconciled.md', 'INDEX.md'):
            data = (self.root/rel).read_text().replace(' · printed 1', '').replace(' · printed 2', '')
            data = data.replace('General prose: 2 pages retain OCR.',
                                'General prose has 2 pages without a whole-page review.')
            self.write(rel, data.encode())
            self.write(self.rel+'/baseline/'+rel, data.encode())
        manifest = self.read(self.rel+'/publication-baseline.json')
        hashes = self.read('reconciliation/published-hashes.json')
        for rel in ('parsed/book-reconciled.md', 'INDEX.md'):
            manifest['products'][rel]['sha256'] = self.sha(rel)
            hashes[rel] = self.sha(rel)
        self.json(self.rel+'/publication-baseline.json', manifest)
        self.json('reconciliation/published-hashes.json', hashes)

    def test_unfoliated_pages_publish_and_replay_without_inventing_folios(self):
        self.set_front_matter_headers()
        publish(self.book)
        whole = (self.root/'parsed/book-reconciled.md').read_text()
        self.assertIn('## PDF page 1\n\n', whole)
        self.assertIn('## PDF page 2\n\n', whole)
        self.assertIn('old two', whole)
        self.assertNotIn('old one', whole)
        self.assertIn('General prose: 1 pages await full source comparison.',
                      (self.root/'INDEX.md').read_text())
        before = self.snapshot()
        publish(self.book)
        self.assertEqual(before, self.snapshot())

    def test_unfoliated_fixture_identity_is_exact(self):
        self.set_front_matter_headers()
        rel = self.rel+'/pages/0001.md'
        original = (self.root/rel).read_text()
        for header in ('# PDF page 10', '# PDF page 1 extra'):
            with self.subTest(header=header):
                self.write(rel, original.replace('# PDF page 1', header, 1).encode())
                pages = self.read(self.rel+'/page-reviews.json')
                pages['0001']['reviewed_reading_sha256'] = self.sha(rel)
                self.json(self.rel+'/page-reviews.json', pages)
                self.rejected_without_writes()

    def test_changed_fixture_refused_before_writes(self):
        self.write(self.rel+'/pages/0001.md', b'changed fixture')
        self.rejected_without_writes()

    def test_control_character_rejected_even_with_matching_fixture_hash(self):
        rel = self.rel+'/pages/0001.md'
        self.write(rel, self.fixture.replace('E=2', 'E=2\x08').encode())
        pages = self.read(self.rel+'/page-reviews.json')
        pages['0001']['reviewed_reading_sha256'] = self.sha(rel)
        self.json(self.rel+'/page-reviews.json', pages)
        self.rejected_without_writes()

    def test_changed_reading_refused_even_with_updated_transport_hash(self):
        self.write('parsed/reconciled-pages/0001.md', b'outside edit')
        hashes = self.read('reconciliation/published-hashes.json')
        hashes['parsed/reconciled-pages/0001.md'] = self.sha('parsed/reconciled-pages/0001.md')
        self.json('reconciliation/published-hashes.json', hashes)
        self.rejected_without_writes()

    def test_missing_figure_review_refused(self):
        self.json(self.rel+'/figure-reviews.json', {})
        self.rejected_without_writes()

    def test_equation_view_disagreement_refused(self):
        self.json(self.rel+'/equation-reviews.json', {'e1': dict(before='E=1', after='E=999')})
        self.rejected_without_writes()

    def test_baseline_path_escape_refused(self):
        manifest = self.read(self.rel+'/publication-baseline.json')
        manifest['products']['INDEX.md']['path'] = '../outside'
        self.json(self.rel+'/publication-baseline.json', manifest)
        self.rejected_without_writes()

    def test_baseline_cannot_be_recaptured(self):
        before = self.snapshot()
        with self.assertRaises(ValueError):
            capture_baseline(self.book)
        self.assertEqual(before, self.snapshot())

    def test_opt_in_does_not_touch_unconfigured_books(self):
        before = self.snapshot()
        book = dict(self.book)
        del book['full_source_review']
        self.assertEqual(publish(book), {'enabled': False})
        self.assertEqual(before, self.snapshot())

    def test_rechecked_table_matches_reading_csv_and_json(self):
        self.add_table()
        result = publish(self.book)
        self.assertEqual(result['reviewed_tables'], 1)
        self.assertIn('| heat | −3 |', (self.root/'parsed/book-reconciled.md').read_text())
        self.assertEqual((self.root/'parsed/tables/t1-selected.csv').read_text(), 'Symbol,Value\nheat,−3\n')
        before = self.snapshot()
        publish(self.book)
        self.assertEqual(before, self.snapshot())

    def test_changed_selected_table_refused(self):
        self.add_table()
        rel = 'parsed/tables/t1-selected.csv'
        self.write(rel, b'Symbol,Value\nheat,999\n')
        hashes = self.read('reconciliation/published-hashes.json')
        hashes[rel] = self.sha(rel)
        self.json('reconciliation/published-hashes.json', hashes)
        self.rejected_without_writes()

    def caption_correction(self):
        tables = self.read(self.rel+'/table-reviews.json')
        tables['t1'].update(caption_after='Untitled data for Problem 11',
                            notes='Full source page identifies the owning problem.')
        self.json(self.rel+'/table-reviews.json', tables)

    def test_table_caption_replays_in_both_catalogues_and_preserves_baseline(self):
        self.add_table()
        original_manifest = self.sha(self.rel+'/publication-baseline.json')
        capture_table_baseline(self.book)
        self.caption_correction()
        before_cells = self.sha('parsed/tables/t1-selected.csv')
        publish(self.book)
        self.assertEqual(self.read('parsed/tables.json')[0]['caption'], 'Untitled data for Problem 11')
        self.assertIn('Untitled data for Problem 11', (self.root/'parsed/TABLES.md').read_text())
        self.assertEqual(self.read(self.rel+'/table-baseline/parsed/tables.json')[0]['caption'], 'Synthetic table')
        self.assertEqual(self.sha(self.rel+'/publication-baseline.json'), original_manifest)
        self.assertEqual(self.sha('parsed/tables/t1-selected.csv'), before_cells)
        before = self.snapshot()
        publish(self.book)
        self.assertEqual(before, self.snapshot())
        # A core rebuild restores the original table products; replay must recover corrections.
        for rel in ('parsed/tables.json', 'parsed/TABLES.md'):
            self.write(rel, (self.root/self.rel/'table-baseline'/rel).read_bytes())
        hashes = self.read('reconciliation/published-hashes.json')
        hashes.update({rel: self.sha(rel) for rel in ('parsed/tables.json', 'parsed/TABLES.md')})
        self.json('reconciliation/published-hashes.json', hashes)
        publish(self.book)
        self.assertEqual(before, self.snapshot())

    def test_table_caption_override_requires_preserved_baseline(self):
        self.add_table()
        self.caption_correction()
        self.rejected_without_writes()

    def correct_table_cells(self, baseline=True):
        self.add_table()
        if baseline:
            capture_table_baseline(self.book)
        path = self.rel+'/evidence/t1-corrected.csv'
        self.write(path, 'Symbol,Value\nheat,−4\n'.encode())
        self.write('parsed/tables/t1-source-review.md', b'Earlier cell decision retained.\n')
        tables = self.read(self.rel+'/table-reviews.json')
        tables['t1']['cells_after'] = dict(selected_csv=path, selected_csv_sha256=self.sha(path),
                    rows=[['Symbol', 'Value'], ['heat', '−4']], reason='Direct source inspection.')
        tables['t1']['reading_table'] = tables['t1']['reading_table'].replace('−3', '−4')
        self.json(self.rel+'/table-reviews.json', tables)
        fixture = self.rel+'/pages/0001.md'
        self.write(fixture, (self.root/fixture).read_bytes().replace('−3'.encode(), '−4'.encode()))
        pages = self.read(self.rel+'/page-reviews.json')
        pages['0001']['additional_evidence'][path] = self.sha(path)
        pages['0001']['reviewed_reading_sha256'] = self.sha(fixture)
        self.json(self.rel+'/page-reviews.json', pages)

    def test_table_cell_correction_replays_without_overwriting_old_cells(self):
        self.correct_table_cells()
        original = self.sha('parsed/tables/t1-selected.csv')
        result = publish(self.book)
        self.assertEqual(result['corrected_table_grids'], 1)
        selected = self.read('parsed/tables.json')[0]
        self.assertEqual(selected['selected_rows'][1][1], '−4')
        self.assertEqual(selected['full_page_review']['record']['rows'][1][1], '−3')
        self.assertEqual(selected['selected_csv'], self.rel+'/evidence/t1-corrected.csv')
        self.assertIn('evidence/t1-corrected.csv', (self.root/'parsed/TABLES.md').read_text())
        self.assertIn('t1-source-review.md', (self.root/'parsed/TABLES.md').read_text())
        self.assertIn('| heat | −4 |', (self.root/'parsed/book-reconciled.md').read_text())
        self.assertEqual(self.sha('parsed/tables/t1-selected.csv'), original)
        before = self.snapshot()
        publish(self.book)
        self.assertEqual(before, self.snapshot())
        for rel in ('parsed/tables.json', 'parsed/TABLES.md'):
            self.write(rel, (self.root/self.rel/'table-baseline'/rel).read_bytes())
        hashes = self.read('reconciliation/published-hashes.json')
        hashes.update({rel: self.sha(rel) for rel in ('parsed/tables.json', 'parsed/TABLES.md')})
        self.json('reconciliation/published-hashes.json', hashes)
        publish(self.book)
        self.assertEqual(before, self.snapshot())

    def test_table_cell_correction_requires_baseline(self):
        self.correct_table_cells(baseline=False)
        self.rejected_without_writes()

    def test_table_cell_correction_requires_unchanged_page_bound_csv(self):
        self.correct_table_cells()
        path = self.rel+'/evidence/t1-corrected.csv'
        original = (self.root/path).read_bytes()
        self.write(path, b'changed evidence')
        self.rejected_without_writes()
        self.write(path, original)
        pages = self.read(self.rel+'/page-reviews.json')
        pages['0001']['additional_evidence'] = {}
        self.json(self.rel+'/page-reviews.json', pages)
        self.rejected_without_writes()

    def test_table_cell_correction_rejects_path_reuse_and_outside_evidence(self):
        self.correct_table_cells()
        tables = self.read(self.rel+'/table-reviews.json')
        for path in ('parsed/tables/t1-selected.csv', '../outside.csv', 'parsed/other.csv'):
            tables['t1']['cells_after']['selected_csv'] = path
            self.json(self.rel+'/table-reviews.json', tables)
            self.rejected_without_writes()

    def test_table_cell_correction_requires_matching_cells_and_reading(self):
        self.correct_table_cells()
        tables = self.read(self.rel+'/table-reviews.json')
        tables['t1']['cells_after']['rows'][1][1] = '999'
        self.json(self.rel+'/table-reviews.json', tables)
        self.rejected_without_writes()
        tables['t1']['cells_after']['rows'][1][1] = '−4'
        tables['t1']['reading_table'] = tables['t1']['reading_table'].replace('−4', '−3')
        self.json(self.rel+'/table-reviews.json', tables)
        self.rejected_without_writes()

    def test_table_catalogue_drift_refused_even_with_updated_transport_hash(self):
        self.add_table()
        capture_table_baseline(self.book)
        self.caption_correction()
        publish(self.book)
        catalogue = self.read('parsed/tables.json')
        catalogue[0]['caption'] = 'Unrelated external edit'
        self.json('parsed/tables.json', catalogue)
        hashes = self.read('reconciliation/published-hashes.json')
        hashes['parsed/tables.json'] = self.sha('parsed/tables.json')
        self.json('reconciliation/published-hashes.json', hashes)
        self.rejected_without_writes()

    def test_table_baseline_cannot_be_recaptured(self):
        self.add_table()
        capture_table_baseline(self.book)
        before = self.snapshot()
        with self.assertRaises(ValueError):
            capture_table_baseline(self.book)
        self.assertEqual(before, self.snapshot())

    def test_changed_table_baseline_refused_before_publication(self):
        self.add_table()
        capture_table_baseline(self.book)
        self.write(self.rel+'/table-baseline/parsed/tables.json', b'[]')
        self.rejected_without_writes()

    def test_missing_table_recheck_refused(self):
        self.add_table()
        self.json(self.rel+'/table-reviews.json', {})
        self.rejected_without_writes()

    def test_reading_table_must_be_derived_from_checked_cells(self):
        self.add_table()
        tables = self.read(self.rel+'/table-reviews.json')
        tables['t1']['reading_table'] = '| unrelated text |'
        self.json(self.rel+'/table-reviews.json', tables)
        self.rejected_without_writes()

    def test_index_corrections_require_reviewed_source_and_unique_anchor(self):
        patch = dict(before='# Synthetic book', after='# Corrected title', source_pages=[2])
        self.json(self.rel+'/index-patches.json', [patch])
        self.rejected_without_writes()
        patch['source_pages'] = [1]
        self.json(self.rel+'/index-patches.json', [patch])
        publish(self.book)
        self.assertTrue((self.root/'INDEX.md').read_text().startswith('# Corrected title'))

    def add_supplement(self):
        crop = self.rel+'/evidence/missing-panel.png'
        full = self.rel+'/evidence/full-page.png'
        self.write(crop, b'directly inspected missing panel')
        self.write(full, b'full source containing missing panel')
        self.json(self.rel+'/supplemental-figures.json', [dict(id='s1', kind='Figure',
                  pdf_page=1, printed_page=1, crop=crop, source_evidence=full,
                  reason='The extractor omitted the second source panel.')])
        fixture = self.rel+'/pages/0001.md'
        self.write(fixture, (self.fixture+f'\n![Restored panel](../../{crop})\n').encode())
        pages = self.read(self.rel+'/page-reviews.json')
        pages['0001']['additional_evidence'] = {p: self.sha(p) for p in (crop, full)}
        pages['0001']['figure_ids'].append('s1')
        pages['0001']['reviewed_reading_sha256'] = self.sha(fixture)
        self.json(self.rel+'/page-reviews.json', pages)
        figures = self.read(self.rel+'/figure-reviews.json')
        figures['s1'] = dict(figures['f1'], id='s1', original_crop=crop,
                             original_crop_sha256=self.sha(crop), description='Recovered second panel')
        self.json(self.rel+'/figure-reviews.json', figures)

    def test_missing_panel_replays_without_mutating_raw_inventory(self):
        self.add_supplement()
        raw = self.sha('parsed/objects.json')
        result = publish(self.book)
        self.assertEqual(result['supplemental_visual_objects'], 1)
        self.assertEqual(result['reviewed_visual_objects'], 2)
        self.assertEqual(self.sha('parsed/objects.json'), raw)
        self.assertEqual(len(self.read(self.rel+'/baseline/parsed/figures.json')), 1)
        self.assertEqual(self.read('parsed/figures.json')[1]['id'], 's1')
        self.assertIn('Recovered second panel', (self.root/'parsed/FIGURES.md').read_text())
        self.assertIn('![Restored panel](../'+self.rel+'/evidence/missing-panel.png)',
                      (self.root/'parsed/book-reconciled.md').read_text())
        before = self.snapshot()
        publish(self.book)
        self.assertEqual(before, self.snapshot())
        # Simulate core publication restoring the original figure inventory.
        self.write('parsed/figures.json', (self.root/self.rel/'baseline/parsed/figures.json').read_bytes())
        hashes = self.read('reconciliation/published-hashes.json')
        hashes['parsed/figures.json'] = self.sha('parsed/figures.json')
        self.json('reconciliation/published-hashes.json', hashes)
        publish(self.book)
        self.assertEqual(before, self.snapshot())

    def test_supplement_cannot_reuse_an_existing_or_duplicate_identity(self):
        self.add_supplement()
        entries = self.read(self.rel+'/supplemental-figures.json')
        self.json(self.rel+'/supplemental-figures.json', entries+entries)
        self.rejected_without_writes()
        entries[0]['id'] = 'f1'
        self.json(self.rel+'/supplemental-figures.json', entries)
        self.rejected_without_writes()

    def test_supplement_requires_reviewed_page_and_direct_record(self):
        self.add_supplement()
        entries = self.read(self.rel+'/supplemental-figures.json')
        entries[0]['pdf_page'] = 2
        self.json(self.rel+'/supplemental-figures.json', entries)
        self.rejected_without_writes()
        entries[0]['pdf_page'] = 1
        self.json(self.rel+'/supplemental-figures.json', entries)
        figures = self.read(self.rel+'/figure-reviews.json')
        del figures['s1']
        self.json(self.rel+'/figure-reviews.json', figures)
        self.rejected_without_writes()

    def test_supplement_requires_unchanged_crop_and_full_source(self):
        self.add_supplement()
        for rel in ('missing-panel.png', 'full-page.png'):
            path = self.rel+'/evidence/'+rel
            original = (self.root/path).read_bytes()
            self.write(path, b'changed image')
            self.rejected_without_writes()
            self.write(path, original)

    def test_supplement_requires_hashed_review_evidence(self):
        self.add_supplement()
        pages = self.read(self.rel+'/page-reviews.json')
        pages['0001']['additional_evidence'] = {}
        self.json(self.rel+'/page-reviews.json', pages)
        self.rejected_without_writes()

    def test_supplement_cannot_live_outside_review_evidence(self):
        self.add_supplement()
        entries = self.read(self.rel+'/supplemental-figures.json')
        for path in ('../outside.png', 'parsed/crops/1.png'):
            entries[0]['crop'] = path
            self.json(self.rel+'/supplemental-figures.json', entries)
            self.rejected_without_writes()

    def test_supplement_requires_exactly_one_image_in_reading_page(self):
        self.add_supplement()
        rel = self.rel+'/pages/0001.md'
        link = f'![Restored panel](../../{self.rel}/evidence/missing-panel.png)\n'
        for text in (self.fixture, self.fixture+link+link):
            self.write(rel, text.encode())
            pages = self.read(self.rel+'/page-reviews.json')
            pages['0001']['reviewed_reading_sha256'] = self.sha(rel)
            self.json(self.rel+'/page-reviews.json', pages)
            self.rejected_without_writes()

    def add_supplemental_table(self):
        self.add_table()
        # A genuine omitted table has no raw object or baseline catalogue row.
        objects = self.read('parsed/objects.json')
        self.json('parsed/objects.json', [o for o in objects if o['id'] != 't1'])
        self.json('parsed/tables.json', [])
        hashes = self.read('reconciliation/published-hashes.json')
        hashes['parsed/tables.json'] = self.sha('parsed/tables.json')
        self.json('reconciliation/published-hashes.json', hashes)
        capture_table_baseline(self.book)
        crop, full, cells = [self.rel+'/evidence/'+name for name in ('table.png', 'full.png', 'cells.csv')]
        self.write(crop, b'inspected table crop')
        self.write(full, b'inspected full table page')
        self.write(cells, (self.root/'parsed/tables/t1-selected.csv').read_bytes())
        pages = self.read(self.rel+'/page-reviews.json')
        pages['0001']['additional_evidence'] = {p: self.sha(p) for p in (crop, full, cells)}
        self.json(self.rel+'/page-reviews.json', pages)
        tables = self.read(self.rel+'/table-reviews.json')
        tables['t1'].update(source_crop=crop, source_crop_sha256=self.sha(crop),
                             selected_csv=cells, selected_csv_sha256=self.sha(cells))
        self.json(self.rel+'/table-reviews.json', tables)
        self.json(self.rel+'/supplemental-tables.json', [dict(id='t1', kind='Table', pdf_page=1,
                  printed_page=1, crop=crop, source_crop=crop, source_evidence=full, selected_csv=cells,
                  selected_rows=tables['t1']['rows'], caption='Synthetic table', footnotes=[],
                  status='direct source comparison', reason='Table absent from OCR inventory.')])

    def test_omitted_table_replays_in_all_views_without_changing_raw_inventory(self):
        self.add_supplemental_table()
        raw = self.sha('parsed/objects.json')
        result = publish(self.book)
        self.assertEqual(result['supplemental_table_grids'], 1)
        self.assertEqual(result['reviewed_tables'], 1)
        self.assertEqual(self.sha('parsed/objects.json'), raw)
        self.assertEqual(self.read(self.rel+'/table-baseline/parsed/tables.json'), [])
        self.assertEqual(self.read('parsed/tables.json')[0]['id'], 't1')
        self.assertIn('evidence/cells.csv', (self.root/'parsed/TABLES.md').read_text())
        self.assertIn('| heat | −3 |', (self.root/'parsed/book-reconciled.md').read_text())
        before = self.snapshot()
        publish(self.book)
        self.assertEqual(before, self.snapshot())
        for rel in ('parsed/tables.json', 'parsed/TABLES.md'):
            self.write(rel, (self.root/self.rel/'table-baseline'/rel).read_bytes())
        hashes = self.read('reconciliation/published-hashes.json')
        hashes.update({rel: self.sha(rel) for rel in ('parsed/tables.json', 'parsed/TABLES.md')})
        self.json('reconciliation/published-hashes.json', hashes)
        publish(self.book)
        self.assertEqual(before, self.snapshot())

    def test_supplemental_table_rejects_cell_and_reading_disagreements(self):
        self.add_supplemental_table()
        entries = self.read(self.rel+'/supplemental-tables.json')
        entries[0]['selected_rows'][1][1] = '999'
        self.json(self.rel+'/supplemental-tables.json', entries)
        self.rejected_without_writes()
        entries[0]['selected_rows'][1][1] = '−3'
        self.json(self.rel+'/supplemental-tables.json', entries)
        rel = self.rel+'/pages/0001.md'
        self.write(rel, self.fixture.encode())
        pages = self.read(self.rel+'/page-reviews.json')
        pages['0001']['reviewed_reading_sha256'] = self.sha(rel)
        self.json(self.rel+'/page-reviews.json', pages)
        self.rejected_without_writes()

    def test_supplemental_table_requires_unchanged_csv_and_source_association(self):
        self.add_supplemental_table()
        entries = self.read(self.rel+'/supplemental-tables.json')
        csv_rel = entries[0]['selected_csv']
        old = (self.root/csv_rel).read_bytes()
        self.write(csv_rel, b'changed cells')
        self.rejected_without_writes()
        self.write(csv_rel, old)
        entries[0]['source_crop'] = 'parsed/crops/1.png'
        self.json(self.rel+'/supplemental-tables.json', entries)
        self.rejected_without_writes()

    def test_supplemental_table_requires_baseline_direct_review_and_unique_id(self):
        self.add_supplemental_table()
        entries = self.read(self.rel+'/supplemental-tables.json')
        self.json(self.rel+'/supplemental-tables.json', entries+entries)
        self.rejected_without_writes()
        self.json(self.rel+'/supplemental-tables.json', entries)
        tables = self.read(self.rel+'/table-reviews.json')
        self.json(self.rel+'/table-reviews.json', {})
        self.rejected_without_writes()
        self.json(self.rel+'/table-reviews.json', tables)
        (self.root/self.rel/'table-publication-baseline.json').unlink()
        self.rejected_without_writes()


if __name__ == '__main__':
    unittest.main()
