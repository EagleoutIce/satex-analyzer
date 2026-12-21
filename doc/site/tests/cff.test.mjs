// GitHub repositories in the references import (bib.ts `identify`, `cff`, `repoEntry`): a repository URL is read from
// its CITATION.cff, a preferred citation (the paper) before the software, else from its metadata.
// Pins: a GitHub URL went through the generic page path and found no record (2026-12-17).
import assert from 'node:assert/strict';
import { test } from './harness.mjs';

const B = self.satexBib;

test('a GitHub URL names its repository, other URLs stay URLs', () => {
  for (const u of ['https://github.com/flowr-analysis/flowr', 'github.com/flowr-analysis/flowr.git', 'https://github.com/flowr-analysis/flowr/tree/main/src'])
    assert.equal(B.identify(u).repo, 'flowr-analysis/flowr', u);
  assert.equal(B.identify('https://gitlab.com/a/b').repo, undefined);
  assert.ok(B.identify('10.1145/3803437.3806402').doi);
});

const CFF = `cff-version: 1.2.0
message: "If you use this software, please cite it as below."
title: "flowR"
version: 2.2.0
doi: 10.5281/zenodo.123
date-released: 2025-03-01
authors:
  - family-names: Sihler
    given-names: Florian
  - name: "The flowR Team"
repository-code: https://github.com/flowr-analysis/flowr
`;

test('a citation file without a preferred citation cites the software', () => {
  const bib = B.cff(CFF, 'flowr-analysis/flowr');
  assert.match(bib, /^@misc\{flowr2025,/);
  assert.match(bib, /author = \{Sihler, Florian and \{The flowR Team\}\}/);
  assert.match(bib, /version = \{2\.2\.0\}/);
  assert.match(bib, /doi = \{10\.5281\/zenodo\.123\}/);
});

test('a preferred citation is the paper', () => {
  const bib = B.cff(`${CFF}preferred-citation:
  type: article
  title: "Slicing R"
  journal: "Empirical Software Engineering"
  year: 2024
  volume: 29
  start: 1
  end: 30
  authors:
    - family-names: Sihler
      given-names: Florian
`, 'flowr-analysis/flowr');
  assert.match(bib, /^@article\{flowr2024,/);
  assert.match(bib, /journal = \{Empirical Software Engineering\}/);
  assert.match(bib, /pages = \{1--30\}/);
  assert.doesNotMatch(bib, /version/);
});

test('a repository without a citation file is cited from its metadata', () => {
  const bib = B.repoEntry({ name: 'flowr', description: 'Static analysis of R', owner: { login: 'flowr-analysis' }, pushed_at: '2026-12-01T00:00:00Z', html_url: 'https://github.com/flowr-analysis/flowr' }, 'flowr-analysis/flowr');
  assert.match(bib, /^@misc\{flowr2026,/);
  assert.match(bib, /title = \{flowr: Static analysis of R\}/);
  assert.match(bib, /author = \{\{flowr-analysis\}\}/);
});

test('folded and literal blocks are one value, the keys after them still read', () => {
  const bib = B.cff(`cff-version: 1.2.0
title: >-
  flowR: A static analysis framework
  for the R programming language
message: |
  Cite it.
authors:
  - given-names: Florian
    family-names: Sihler
    orcid: 'https://orcid.org/0000'
date-released: 2024-05-01
`, 'flowr-analysis/flowr');
  assert.match(bib, /title = \{flowR: A static analysis framework for the R programming language\}/);
  assert.match(bib, /author = \{Sihler, Florian\}/);
  assert.match(bib, /year = \{2024\}/);
});

test('the services searched as one types read their answers as candidates', () => {
  const [dblp, crossref, github] = B.SEARCHES;
  const d = B.candidates(dblp, { result: { hits: { hit: [{ info: { title: 'Statically Analyzing the Dataflow of R Programs.', authors: { author: [{ text: 'Florian Sihler' }, { text: 'Matthias Tichy' }] }, year: '2025', venue: 'PACMPL', doi: '10.1145/3763087', key: 'journals/pacmpl/SihlerT25' } }] } } });
  assert.deepEqual(d[0], { title: 'Statically Analyzing the Dataflow of R Programs', who: 'Florian Sihler, Matthias Tichy', year: '2025', where: 'PACMPL', source: 'dblp', id: '10.1145/3763087' });
  // one author is an object, not a list; no DOI: its dblp record
  const lone = B.candidates(dblp, { result: { hits: { hit: { info: { title: 'X', authors: { author: { text: 'A' } }, key: 'conf/x/A1' } } } } });
  assert.equal(lone[0].who, 'A');
  assert.equal(lone[0].id, 'https://dblp.org/rec/conf/x/A1.bib');
  const c = B.candidates(crossref, { message: { items: [{ DOI: '10.1/x', title: ['T'], author: [{ given: 'F', family: 'S' }], issued: { 'date-parts': [[2024]] }, 'container-title': ['J'] }] } });
  assert.equal(c[0].id, '10.1/x');
  assert.equal(c[0].who, 'F S');
  const g = B.candidates(github, { items: [{ full_name: 'flowr-analysis/flowr', description: 'R analysis', owner: { login: 'flowr-analysis' }, html_url: 'https://github.com/flowr-analysis/flowr', stargazers_count: 50, pushed_at: '2026-01-01' }] });
  assert.equal(B.identify(g[0].id).repo, 'flowr-analysis/flowr');
  // an answer of another shape gives none, never an error
  assert.deepEqual(B.candidates(dblp, { error: 'rate limit' }), []);
});

// Intuition: an imported repository's owner, name and description go into BibTeX as text, so `_ & % #` are escaped
// as the server's RIS and CSL imports escape them (mod.rs `safe`); the URL stays as it is. Pins `{data_lab}` and
// `R&D` imported raw, which broke the build with "Missing $ inserted" (x2 finding 3).
test('cff: imported text escaped, URLs raw', () => {
  const bib = B.repoEntry({ name: 'my_tool', description: 'R&D for 100% of #tags, \\_ kept', owner: { login: 'data_lab' }, pushed_at: '2026-01-01', html_url: 'https://github.com/data_lab/my_tool' }, 'data_lab/my_tool');
  assert.match(bib, /author = \{\{data\\_lab\}\}/);
  assert.match(bib, /title = \{my\\_tool: R\\&D for 100\\% of \\#tags, \\_ kept\}/);
  assert.match(bib, /url = \{https:\/\/github\.com\/data_lab\/my_tool\}/);
  const c = B.cff('cff-version: 1.2.0\ntitle: A_B & C\nauthors:\n  - family-names: O_Neil\n', 'x/y');
  assert.match(c, /title = \{A\\_B \\& C\}/); assert.match(c, /author = \{O\\_Neil\}/);
});
