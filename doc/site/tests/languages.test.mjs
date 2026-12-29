import assert from 'node:assert/strict';
import { test } from './harness.mjs';

const files = (...texts) => self.satexLanguageFiles(texts);
const asks = (text, name) => [`${name}.ldf`, `babel-${name}.tex`, `babel-${name}.ini`].every((f) => files(text).includes(f));

test('languages: every way to name a language to babel asks for its files', () => {
  for (const text of [
    '\\usepackage[ngerman]{babel}',
    '\\documentclass[11pt,french]{article}\n\\usepackage{babel}',
    '\\usepackage[english,\n  main=ngerman]{babel}',
    '\\usepackage[ngerman, provide=*]{babel}',
    '\\PassOptionsToPackage{german}{babel}',
    '\\usepackage{babel}\n\\babelprovide[import, main]{icelandic}',
    '\\usepackage{babel}\n\\babelprovide[import=de-AT]{austrian}',
  ]) {
    const name = /ngerman|french|german|icelandic|de-AT/.exec(text)[0];
    assert.ok(asks(text, name), `${name} of ${text}`);
  }
});

test('languages: a project without babel asks for none', () => {
  assert.deepEqual(files('\\documentclass[english]{article}'), []);
  assert.ok(asks('\\documentclass[ngerman]{article}', 'ngerman') === false);
  assert.ok(files('\\documentclass[ngerman]{article}', '\\usepackage{babel}').includes('ngerman.ldf'), 'the option and the package in two files');
});
