# Book review publication

Follow `README.md` and the parent `AGENTS.md`. Work on the existing review feature branch. Corpora, source PDFs, review fixtures and generated evidence stay outside Git.

Record direct inspection only after viewing the source. A page count, OCR agreement or model confidence is not source verification. Preserve raw products and prior decisions. Test replay guards and final publication hashes when changing publication code.

Run stdlib checks with `python3 -B -m unittest discover -s tests -v`. Task-local scripts/configurations target independent staging corpora until a book passes its declared review scope and integrity checks.
